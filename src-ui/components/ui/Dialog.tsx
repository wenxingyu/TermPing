import { useLayoutEffect, useRef, type KeyboardEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { X } from 'lucide-react';

// Keep WebKitGTK out of the native modal top layer on Linux.
const useOverlay = /Linux/i.test(navigator.userAgent);

export default function Dialog({
  title,
  children,
  close,
}: {
  title: string;
  children: ReactNode;
  close: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const { t } = useTranslation();
  useLayoutEffect(() => {
    const node = ref.current!;
    if (!useOverlay) {
      node.showModal();
      return () => node.close();
    }
    const root = document.getElementById('root')!;
    const previous = document.activeElement;
    const wasInert = root.inert;
    root.inert = true;
    node.querySelector('button')?.focus({ preventScroll: true });
    return () => {
      root.inert = wasInert;
      if (previous instanceof HTMLElement && previous.isConnected) {
        previous.focus({ preventScroll: true });
      }
    };
  }, []);

  function handleKey(event: KeyboardEvent<HTMLDialogElement>) {
    if (event.nativeEvent.isComposing || event.defaultPrevented) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'Tab') {
      const controls = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(
        'button, input, select, textarea, a[href], [tabindex]',
      )).filter(el => el.tabIndex >= 0 && !el.matches(':disabled') && el.getClientRects().length);
      const first = controls[0];
      const last = controls[controls.length - 1];
      if (document.activeElement === (event.shiftKey ? first : last)) {
        event.preventDefault();
        (event.shiftKey ? last : first)?.focus();
      }
    }
  }

  const dialog = (
    <dialog ref={ref} open={useOverlay || undefined} aria-modal="true" aria-label={title}
      onCancel={close} onKeyDown={useOverlay ? handleKey : undefined}>
      <button type="button" className="dialog-close" aria-label={t('overview.close')} onClick={close}>
        <X size={19} />
      </button>
      {children}
    </dialog>
  );
  return useOverlay
    ? createPortal(<div className="modal-mask dialog-overlay">{dialog}</div>, document.body)
    : dialog;
}
