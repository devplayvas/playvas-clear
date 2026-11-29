interface Props {
  /** `true`, `false`, or `"some"` when only part of what it stands for is selected. */
  state: boolean | "some";
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}

/** A check box with a third, partly selected state. */
export function Check({ state, disabled, onChange }: Props) {
  return (
    <input
      type="checkbox"
      className="chk"
      checked={state === true}
      disabled={disabled}
      ref={(element) => {
        if (element) element.indeterminate = state === "some";
      }}
      onClick={(event) => event.stopPropagation()}
      onChange={(event) => onChange(event.target.checked)}
    />
  );
}
