import type { ReactNode } from "react";
import { size } from "../format";
import { t } from "../i18n";
import { Icon } from "../icons";

interface Props {
  /** Bytes the selection would free. */
  bytes: number;
  /** What is selected, e.g. the number of items and files. */
  note: string;
  /** Shown before the buttons, e.g. how the selection is removed. */
  mark?: ReactNode;
  empty: boolean;
  onClear: () => void;
  onReview: () => void;
}

/** The selection of a list and the button that opens its confirmation window. */
export function PickBar({ bytes, note, mark, empty, onClear, onReview }: Props) {
  return (
    <div className="card pickbar">
      <span className="sub">{t("selected")}</span>
      <b className="amt num">{size(bytes)}</b>
      <span className="sub num note">{note}</span>
      <span className="sp" />
      {mark}
      <button className="btn plain" disabled={empty} onClick={onClear}>
        {t("deselect")}
      </button>
      <button className="btn pri review" disabled={empty} onClick={onReview}>
        <Icon name="clean" />
        {t("reviewRemoval")}
      </button>
    </div>
  );
}
