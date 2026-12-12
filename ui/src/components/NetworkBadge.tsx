import type { Network } from "../lib/core";
import { LOGOS, NETWORKS, badgeBackground } from "../lib/networks";
import "./NetworkBadge.css";

type Logo = { d: string; transform?: string; evenOdd?: boolean };

/**
 * The network's app icon as a small rounded square in its colours (Instagram's gradient, WhatsApp green...) with
 * the logo in white; omnia-android's `NetworkBadge`. Drawn over an avatar's corner, with a canvas-coloured outline
 * so it looks cut out of the avatar.
 */
export function NetworkBadge(props: { network: Network; size?: number; outline?: boolean }) {
  const look = () => NETWORKS[props.network];
  const logo = (): Logo => LOGOS[look().icon];
  const size = () => props.size ?? 20;
  // The outline scales with the badge, 1 to 2 px (the phone's `(size * 0.08f).coerceIn(1.dp, 2.dp)`).
  const outline = () => Math.min(2, Math.max(1, size() * 0.08));
  return (
    <span
      class="network-badge"
      classList={{ outlined: props.outline !== false }}
      style={{
        width: `${size()}px`,
        height: `${size()}px`,
        background: badgeBackground(look()),
        ...(props.outline !== false ? { "border-width": `${outline()}px` } : {}),
      }}
      title={look().name}
      role="img"
      aria-label={look().name}
    >
      <svg viewBox="0 0 24 24" width="100%" height="100%" fill="#fff" aria-hidden="true">
        <path d={logo().d} transform={logo().transform} fill-rule={logo().evenOdd ? "evenodd" : undefined} />
      </svg>
    </span>
  );
}
