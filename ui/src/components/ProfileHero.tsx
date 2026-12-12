import { createResource, createSignal } from "solid-js";
import { core, errorText } from "../lib/core";
import { pickPicture } from "../lib/overlays";
import { session } from "../lib/session";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";

/** Bumped when the photo changes, so the hero and the sidebar's header both fetch the profile again. */
const [profileVersion, setProfileVersion] = createSignal(0);

/** The user's name: the display name, else the part of the ID before the colon. */
function nameOf(displayName: string | null | undefined, id: string): string {
  return displayName || id.replace(/^@/, "").split(":")[0] || "omnia";
}

/** The compact profile at the top of Settings' sidebar: the photo and the name; a click opens the Account section. */
export function ProfileHeader(props: { onClick: () => void }) {
  const [profile] = createResource(profileVersion, () => core.myProfile().catch(() => null));
  const id = () => session.userId() ?? "";
  const name = () => nameOf(profile()?.displayName, id());
  return (
    <button class="settings-profile" title="Your account" onClick={props.onClick}>
      <Avatar id={id()} name={name()} avatar={profile()?.avatar} size={36} />
      <span class="settings-profile-text">
        <span class="settings-profile-name">{name()}</span>
        <small>{id()}</small>
      </span>
    </button>
  );
}

/** Telegram's centred profile at the top of the Account section (omnia-android's `OmniaProfileHero`): a large photo
 * with a camera badge to change it, the name and the user ID. */
export function ProfileHero(props: { onError: (message: string | null) => void }) {
  const [profile] = createResource(profileVersion, () => core.myProfile().catch(() => null));
  const [busy, setBusy] = createSignal(false);

  async function change() {
    props.onError(null);
    const bytes = await pickPicture();
    if (!bytes) return;
    setBusy(true);
    try {
      await core.setMyAvatar(bytes);
      setProfileVersion(profileVersion() + 1);
    } catch (e) {
      props.onError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const id = () => session.userId() ?? "";
  const name = () => nameOf(profile()?.displayName, id());

  return (
    <div class="profile-hero" id="setting-account-photo">
      <div class="profile-photo">
        <Avatar id={id()} name={name()} avatar={profile()?.avatar} size={64} />
        <button class="profile-camera" aria-label="Change your photo" title="Change your photo" disabled={busy()} onClick={change}>
          <Icon name="camera" size={16} />
        </button>
      </div>
      <div class="profile-name selectable">{name()}</div>
      <div class="profile-id selectable">{id()}</div>
    </div>
  );
}
