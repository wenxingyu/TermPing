import { Mail, Monitor, Send, Server, Volume2, Webhook, Bell } from 'lucide-react';
import type { ChannelKey } from '@/lib/types';

const icons = { webhook: Webhook, telegram: Send, sound: Volume2, desktop: Monitor, email: Mail, gotify: Server };

export default function ChannelIcon({ channel, size = 17 }: { channel: string; size?: number }) {
  const Icon = Object.prototype.hasOwnProperty.call(icons, channel) ? icons[channel as ChannelKey] : Bell;
  return <Icon size={size} />;
}
