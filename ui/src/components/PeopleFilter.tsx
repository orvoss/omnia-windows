import { onCleanup } from "solid-js";
import { peopleQuery, setPeopleQuery } from "../lib/people";
import { Icon } from "./Icon";
import "./ContactCard.css";

/** The filter box above the People list: narrows the people by name as you type; Esc clears it. */
export function PeopleFilter() {
  // Leaving People forgets the filter.
  onCleanup(() => setPeopleQuery(""));
  return (
    <label class="people-filter">
      <Icon name="search" size={16} />
      <input
        placeholder="Filter people"
        aria-label="Filter people"
        value={peopleQuery()}
        onInput={(e) => setPeopleQuery(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key !== "Escape" || peopleQuery() === "") return;
          // Clears the box; the side pane keeps its Esc for the next press.
          e.preventDefault();
          e.stopPropagation();
          setPeopleQuery("");
        }}
      />
    </label>
  );
}
