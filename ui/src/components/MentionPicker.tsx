import { For, createEffect } from "solid-js";
import { ROOM_MENTION, type Member } from "../lib/mentions";
import { Avatar } from "./Avatar";
import "./MentionPicker.css";

/** The list over the composer while typing `@name`: the matching members, and `@room` if the user may. */
export function MentionPicker(props: { items: Member[]; selected: number; onPick: (member: Member) => void; onHover: (index: number) => void }) {
  let list!: HTMLDivElement;
  createEffect(() => {
    props.selected;
    list.querySelector<HTMLElement>(".mention-item.selected")?.scrollIntoView({ block: "nearest" });
  });
  return (
    <div class="mention-picker" role="listbox" ref={list}>
      <For each={props.items}>
        {(m, i) => (
          <div
            class="mention-item"
            classList={{ selected: i() === props.selected }}
            role="option"
            aria-selected={i() === props.selected}
            // Keep the focus in the text box.
            onMouseDown={(e) => e.preventDefault()}
            onMouseMove={() => props.onHover(i())}
            onClick={() => props.onPick(m)}
          >
            <Avatar id={m.userId} name={m.name} avatar={m.avatar} size={28} />
            <span class="mention-name">{m.userId === ROOM_MENTION ? "@room" : m.name}</span>
            <span class="mention-id">{m.userId === ROOM_MENTION ? "Notify everyone" : m.userId}</span>
          </div>
        )}
      </For>
    </div>
  );
}
