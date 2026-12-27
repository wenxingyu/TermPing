//! One same-user pipe owner per Windows session coordinates all CLI and desktop cards.
use super::{resolution::Tracker, *};
use notify_ipc::{read_frame, write_frame, Listener, Stream};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    os::windows::io::AsRawHandle,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;

const MAX_VISIBLE: usize = 3;
const MAX_PENDING: usize = 128;
const ANIMATION: Duration = Duration::from_millis(160);
const POLL: Duration = Duration::from_millis(750);
type Message = Notice<DesktopCard>;

fn endpoint() -> io::Result<PathBuf> {
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(format!(
        r"\\.\pipe\ai-cli-notify-cards-{}-{session}-{PROTOCOL}",
        notify_ipc::user_identity()?
    )))
}

pub(in crate::platform::windows) fn forward<C: Serialize>(
    notice: &Notice<C>,
) -> Option<io::Result<()>> {
    forward_to(&endpoint().ok()?, notice)
}

fn forward_to<C: Serialize>(path: &std::path::Path, notice: &Notice<C>) -> Option<io::Result<()>> {
    let mut peer = Stream::connect(path, Instant::now() + Duration::from_secs(2)).ok()?;
    Some((|| {
        write_frame(&mut peer, notice)?;
        let mut ack = [0];
        peer.read_exact(&mut ack)?;
        if ack != *b"1" {
            return Err(io::Error::other("popup queue unavailable"));
        }
        Ok(())
    })())
}

fn ready() -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(b"1")?;
    stdout.flush()
}

pub(super) fn run(first: Message) -> io::Result<()> {
    let endpoint = endpoint()?;
    // Simultaneous first notifications can both launch helpers. Only the pipe
    // owner runs a window loop; a losing helper forwards its first card.
    let mut listener = match Listener::bind(&endpoint) {
        Ok(listener) => listener,
        Err(error) => {
            forward(&first).ok_or(error)??;
            return ready();
        }
    };
    unsafe { register()? };
    let mut stack = Stack::new()?;
    stack.accept(first)?;
    ready()?;
    serve(&mut listener, &mut stack)
}

fn serve(listener: &mut Listener, stack: &mut Stack) -> io::Result<()> {
    loop {
        stack.pump();
        let timeout = stack.refresh(Instant::now())?;
        // Drain pending connections before retiring the last window.
        if let Some(mut peer) = listener.accept(Duration::ZERO)? {
            peer.set_deadline(Instant::now() + Duration::from_millis(500));
            let ok = read_frame::<Message>(&mut peer)
                .and_then(|msg| stack.accept(msg))
                .is_ok();
            let _ = peer.write_all(if ok { b"1" } else { b"0" });
            continue;
        }
        let Some(pending) = listener.pending_event() else {
            continue;
        };
        if stack.live.is_empty() && stack.queue.is_empty() {
            return Ok(());
        }
        unsafe {
            let handle = pending.as_raw_handle();
            if MsgWaitForMultipleObjectsEx(1, &handle, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                == windows_sys::Win32::Foundation::WAIT_FAILED
            {
                return Err(io::Error::last_os_error());
            }
        }
    }
}

struct Entry {
    notice: Message,
    watch: Option<Tracker>,
}

struct Live {
    // The Rc keeps the address passed to GWLP_USERDATA stable during reflow.
    card: Rc<CardWindow>,
    hwnd: HWND,
    entry: Entry,
    expires: Option<Instant>,
    y: i32,
    motion: Option<(Instant, i32, i32)>,
}

impl Drop for Live {
    fn drop(&mut self) {
        if !self.card.closed.get() {
            unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

fn countdown(now: Instant, seconds: u64) -> Option<Instant> {
    (1..=3600)
        .contains(&seconds)
        .then(|| now + Duration::from_secs(seconds))
}

fn slide(from: i32, to: i32, elapsed: Duration) -> i32 {
    let t = (elapsed.as_secs_f64() / ANIMATION.as_secs_f64()).min(1.0);
    to - (f64::from(to - from) * (1.0 - t).powi(3)).round() as i32
}

impl Live {
    fn move_to(&mut self, destination: i32, x: i32, now: Instant, animate: bool) -> bool {
        if self.y == destination {
            self.motion = None;
            return false;
        }
        if self.motion.is_none_or(|(_, _, end)| end != destination) {
            self.motion = Some((now, self.y, destination));
        }
        let (start, from, to) = self.motion.unwrap();
        self.y = if animate {
            slide(from, to, now.saturating_duration_since(start))
        } else {
            to
        };
        unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                x,
                self.y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
            );
        }
        self.y != destination
    }
}

struct Stack {
    area: RECT,
    dpi: i32,
    animate: bool,
    live: Vec<Live>,
    queue: VecDeque<Entry>,
    poll_at: Instant,
}

impl Stack {
    fn new() -> io::Result<Self> {
        let mut area = RECT::default();
        let mut effects = 0i32;
        unsafe {
            if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0) == 0 {
                return Err(io::Error::last_os_error());
            }
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut effects as *mut i32).cast(),
                0,
            );
        }
        Ok(Self {
            area,
            dpi: unsafe { GetDpiForSystem() as i32 }.max(96),
            animate: effects != 0,
            live: Vec::new(),
            queue: VecDeque::new(),
            poll_at: Instant::now(),
        })
    }

    fn accept(&mut self, mut notice: Message) -> io::Result<()> {
        if notice.protocol != PROTOCOL {
            return Err(io::Error::other("popup version mismatch"));
        }
        if notice.kind != NotificationKind::Confirm && notice.session.is_some() {
            let keep = |entry: &Entry| {
                entry.notice.kind != NotificationKind::Confirm
                    || entry.notice.session != notice.session
                    || entry.notice.timestamp > notice.timestamp
            };
            self.queue.retain(&keep);
            self.live.retain(|item| keep(&item.entry));
        }
        if self.queue.len() >= MAX_PENDING {
            return Err(io::Error::other("popup queue full"));
        }
        let watch = notice
            .confirmation
            .take()
            .map(|data| Tracker::new(data, notice.source == "claude"));
        self.queue.push_back(Entry { notice, watch });
        self.refresh(Instant::now()).map(|_| ())
    }

    fn pump(&self) {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                let root = GetAncestor(msg.hwnd, GA_ROOT);
                if !root.is_null()
                    && self
                        .live
                        .iter()
                        .any(|item| item.hwnd == root && !item.card.closed.get())
                {
                    if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                        DestroyWindow(root);
                        continue;
                    }
                    if IsDialogMessageW(root, &msg) != 0 {
                        continue;
                    }
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn refresh(&mut self, now: Instant) -> io::Result<u32> {
        let poll = now >= self.poll_at;
        if poll {
            self.poll_at = now + POLL;
        }
        self.live.retain_mut(|item| {
            !item.card.closed.get()
                && item.expires.is_none_or(|deadline| deadline > now)
                && !(poll && item.entry.watch.as_mut().is_some_and(Tracker::resolved))
        });
        let gap = scale(12, self.dpi);
        let mut bottom = self.area.bottom - gap;
        let mut moving = false;
        let mut wake = None;
        for item in &mut self.live {
            let y = bottom - item.card.bounds.bottom;
            let x = self.area.right - gap - item.card.bounds.right;
            moving |= item.move_to(y, x, now, self.animate);
            bottom = y - gap;
            if let Some(t) = item.expires {
                wake = Some(wake.map_or(t, |old: Instant| old.min(t)));
            }
            if item.entry.watch.is_some() {
                wake = Some(wake.map_or(self.poll_at, |t| t.min(self.poll_at)));
            }
        }
        if moving {
            return Ok(15);
        }
        while self.live.len() < MAX_VISIBLE {
            let Some(entry) = self.queue.front_mut() else {
                break;
            };
            if entry.watch.as_mut().is_some_and(Tracker::resolved) {
                self.queue.pop_front();
                continue;
            }
            let card = Rc::new(unsafe { CardWindow::new(&entry.notice, self.area, self.dpi)? });
            let y = bottom - card.bounds.bottom;
            if y < self.area.top + gap && !self.live.is_empty() {
                break;
            }
            let entry = self.queue.pop_front().unwrap();
            let x = self.area.right - gap - card.bounds.right;
            let hwnd = unsafe { show(&card, x, y)? };
            let expires = countdown(Instant::now(), entry.notice.seconds);
            self.live.push(Live {
                card,
                hwnd,
                entry,
                y,
                motion: None,
                expires,
            });
            bottom = y - gap;
            wake = Some(now);
        }
        Ok(wake.map_or(u32::MAX, |t| {
            t.saturating_duration_since(now)
                .as_millis()
                .min(u32::MAX as u128) as u32
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: u64) -> Message {
        Notice {
            protocol: PROTOCOL,
            card: DesktopCard {
                heading: format!("任务 {id}"),
                context: "Claude 已完成 · 示例项目".into(),
                result: "第一行\n第二行".into(),
                prompt: String::new(),
                duration: "10s".into(),
                english: false,
            },
            session: Some("claude:demo".into()),
            timestamp: id,
            kind: NotificationKind::Complete,
            dark: false,
            source: "claude".into(),
            seconds: 0,
            confirmation: None,
            target: None,
        }
    }

    #[test]
    fn workspace_button_fits_in_both_languages_at_common_scalings() {
        let mut msg = message(1);
        msg.target = Some(Workspace {
            handle: 0,
            pid: 0,
            maximize: false,
        });
        for english in [false, true] {
            msg.card.english = english;
            for dpi in [96, 120, 144, 192] {
                unsafe {
                    let card = CardWindow::new(&msg, rect(0, 0, 1920, 1080), dpi).unwrap();
                    let dc = GetDC(null_mut());
                    let text = Text::new(card.action, card.action_bounds, 0, LINE, &card._fonts[3]);
                    let mut size = windows_sys::Win32::Foundation::SIZE::default();
                    let old = SelectObject(dc, text.font);
                    let ok = GetTextExtentPoint32W(
                        dc,
                        text.value.as_ptr(),
                        text.value.len() as i32,
                        &mut size,
                    );
                    SelectObject(dc, old);
                    ReleaseDC(null_mut(), dc);
                    assert_ne!(ok, 0);
                    assert!(
                        card.action_bounds.right - card.action_bounds.left
                            >= size.cx + scale(16, dpi)
                    );
                    assert!(card.action_bounds.left > card.bounds.left);
                    assert!(card.divider < card.action_bounds.top);
                }
            }
        }
    }

    #[test]
    fn long_paragraphs_keep_spacing_and_mark_omitted_lines() {
        let mut msg = message(1);
        msg.card.result = "一行内容\n".repeat(10);
        let card = unsafe { CardWindow::new(&msg, rect(0, 0, 1920, 1080), 96).unwrap() };
        let paragraphs = &card.text[2..card.text.len() - 1];
        assert!((2..10).contains(&paragraphs.len()));
        assert!(paragraphs
            .windows(2)
            .all(|pair| pair[0].bounds.bottom < pair[1].bounds.top));
        assert_eq!(paragraphs.last().unwrap().value.last(), Some(&('…' as u16)));
        assert!(paragraphs.last().unwrap().bounds.bottom < card.divider);
    }

    #[test]
    fn native_cards_reflow_in_order_and_share_the_message_loop_with_ipc() {
        unsafe { register().unwrap() };
        let mut stack = Stack::new().unwrap();
        // Exercise real HWNDs away from the visible desktop.
        stack.area = rect(-30000, -30000, -28000, -27000);
        stack.animate = true;
        for id in 1..=5 {
            let mut msg = message(id);
            if id == 4 {
                msg.seconds = 10;
            }
            if id == 2 {
                msg.target = Some(Workspace {
                    handle: 0,
                    pid: 0,
                    maximize: false,
                });
            }
            stack.accept(msg).unwrap();
        }
        let ids = |stack: &Stack| {
            stack
                .live
                .iter()
                .map(|item| item.entry.notice.timestamp)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&stack), [1, 2, 3]);
        assert_eq!(stack.queue.len(), 2);
        let bottom = stack.live[0].y;
        let old = stack.live[1].y;
        assert!(old + stack.live[1].card.bounds.bottom < bottom);
        unsafe {
            SendMessageW(stack.live[0].hwnd, WM_LBUTTONUP, 0, 0);
            assert!(!stack.live[0].card.closed.get());
            SendMessageW(stack.live[0].hwnd, WM_COMMAND, CLOSE as usize, 0);
        }
        let now = Instant::now();
        stack.refresh(now).unwrap();
        stack.refresh(now + ANIMATION / 2).unwrap();
        assert!(old < stack.live[0].y && stack.live[0].y < bottom);
        stack.refresh(now + ANIMATION).unwrap();
        assert_eq!(ids(&stack), [2, 3, 4]);
        assert_eq!(stack.live[0].y, bottom);
        let expiry = stack.live[2].expires.unwrap();
        assert!(expiry >= now + Duration::from_secs(10));
        stack.refresh(expiry).unwrap();
        assert_eq!(ids(&stack), [2, 3, 5]);
        unsafe {
            SendMessageW(stack.live[0].hwnd, WM_LBUTTONUP, 0, 0);
        }
        stack.animate = false;
        stack.refresh(Instant::now()).unwrap();
        assert_eq!(ids(&stack), [3, 5]);
        stack.live.clear();

        // A completion must only remove earlier requests in its own session.
        for id in [1, 2, 4, 5] {
            let mut msg = message(id);
            msg.kind = NotificationKind::Confirm;
            if id == 2 {
                msg.session = Some("codex:other".into());
            }
            stack.accept(msg).unwrap();
        }
        stack.accept(message(3)).unwrap();
        assert_eq!(ids(&stack), [2, 4, 5]);
        assert_eq!(stack.queue.front().unwrap().notice.timestamp, 3);
        stack.accept(message(6)).unwrap();
        assert_eq!(ids(&stack), [2, 3, 6]);
        stack.live.clear();

        // A queued request answered before promotion must never flash on screen.
        let mut file = tempfile::Builder::new()
            .suffix(".jsonl")
            .tempfile()
            .unwrap();
        for id in 1..=3 {
            stack.accept(message(id)).unwrap();
        }
        let mut waiting = message(4);
        waiting.kind = NotificationKind::Confirm;
        waiting.confirmation = Some(ConfirmationWatch {
            path: file.path().to_owned(),
            offset: 0,
            call_id: Some("answered".into()),
            asynchronous: false,
            turn_id: None,
        });
        stack.accept(waiting).unwrap();
        writeln!(
            file,
            "{}",
            serde_json::json!({"type":"user","message":{"content":[
            {"type":"tool_result","tool_use_id":"answered"}]}})
        )
        .unwrap();
        stack.live.remove(0);
        stack.refresh(Instant::now()).unwrap();
        assert!(stack.queue.is_empty());
        assert_eq!(ids(&stack), [2, 3]);
        stack.live.clear();

        let path = PathBuf::from(format!(
            r"\\.\pipe\notify-popup-test-{}",
            std::process::id()
        ));
        let mut listener = Listener::bind(&path).unwrap();
        let mut start = message(7);
        start.seconds = 2;
        stack.accept(start).unwrap();
        let client = std::thread::spawn(move || {
            let mut next = message(8);
            next.seconds = 1;
            forward_to(&path, &next).unwrap().unwrap();
        });
        serve(&mut listener, &mut stack).unwrap();
        client.join().unwrap();
        assert!(stack.live.is_empty());
    }
}
