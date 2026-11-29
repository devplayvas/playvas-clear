import { size } from "../format";
import { t } from "../i18n";
import { Icon } from "../icons";

interface Props {
  /** Bytes the selection would free. */
  bytes: number;
  /** What is selected, e.g. the number of items and files. */
  note: string;
  empty: boolean;
  /** What the button is called; by what the list holds. */
  label?: string;
  /** Part of the row above the list instead of a row of its own. */
  inline?: boolean;
  onClear: () => void;
  onReview: () => void;
}

/** The selection of a list and the button that opens its confirmation window. */
export function PickBar({ bytes, note, empty, label, inline, onClear, onReview }: Props) {
  return (
    <div className={inline ? "pickbar inline" : "card pickbar"}>
      <span className="sub">{t("selected")}</span>
      <b className="amt num">{size(bytes)}</b>
      <span className="sub num note">{note}</span>
      <span className="sp" />
      <button className="btn plain" disabled={empty} onClick={onClear}>
        {t("deselect")}
      </button>
      <button className="btn pri review" disabled={empty} onClick={onReview}>
        <Icon name="trash" />
        {label ?? t("removeChecked")}
      </button>
    </div>
  );
}
