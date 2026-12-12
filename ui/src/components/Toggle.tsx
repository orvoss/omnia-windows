import { Show } from "solid-js";

/** A settings row with a switch: a label, a small line under it and the switch drawn from the checkbox. */
export function Toggle(props: { id?: string; label: string; detail?: string; checked: boolean; disabled?: boolean; onChange: (on: boolean) => void }) {
  return (
    <label class="settings-switch" id={props.id && `setting-${props.id}`} classList={{ disabled: props.disabled }}>
      <span class="settings-switch-text">
        {props.label}
        <Show when={props.detail}>
          <small>{props.detail}</small>
        </Show>
      </span>
      <input type="checkbox" role="switch" checked={props.checked} disabled={props.disabled} onChange={(e) => props.onChange(e.currentTarget.checked)} />
    </label>
  );
}
