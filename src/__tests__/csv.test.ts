// Lists saved for spreadsheets: every cell reads back as written, and no
// file name or path can turn into a formula.
import { describe, expect, it } from "vitest";
import { cell, csv, exportName, fileRow } from "../csv";
import { t } from "../i18n";

describe("lists for spreadsheets", () => {
  it("quotes what would break a row, and doubles quotes", () => {
    expect(cell("plain.mp4")).toBe("plain.mp4");
    expect(cell("a,b.txt")).toBe('"a,b.txt"');
    expect(cell('say "hi".txt')).toBe('"say ""hi"".txt"');
    expect(cell("two\nlines")).toBe('"two\nlines"');
    expect(cell(12345)).toBe("12345");
  });

  it("keeps text that starts like a formula as text", () => {
    for (const name of ["=HYPERLINK(1)", "+1", "-backup.zip", "@SUM(A1)", "\tx", "\rx"]) expect(cell(name).replace(/^"/, "").startsWith("'")).toBe(true);
    expect(cell("=a,b")).toBe(`"'=a,b"`);
    // Numbers are numbers, negative or not.
    expect(cell(-1)).toBe("-1");
  });

  it("writes one line for each row, ended by CRLF", () => {
    expect(csv(["a", "b"], [["1", 2], ["x,y", 3]])).toBe('a,b\r\n1,2\r\n"x,y",3\r\n');
  });

  it("gives the size in bytes and as read, and the kind by name", () => {
    const row = fileRow("C:\\v\\a.mp4", "a.mp4", 1536, 0, 0);
    expect(row.slice(0, 3)).toEqual(["C:\\v\\a.mp4", "a.mp4", 1536]);
    expect(row[4]).toBe("");
    expect(row[5]).toBe(t("kindVideo"));
    expect(fileRow("x", "x", 1, 0, 99)[5]).toBe(t("kindOther"));
  });

  it("names the file after the list, the drive and the minute, with nothing that could leave the folder", () => {
    const at = new Date(2026, 11, 4, 21, 40);
    expect(exportName("bigFiles", "C:\\", at)).toBe(`PlayvasClear_${t("bigFiles").replace(/\s/g, "")}_C_20261204-2140.csv`);
    expect(exportName("duplicates", "C:\\D:\\", at)).toMatch(/_CD_20261204-2140\.csv$/);
    expect(exportName("tabMap", "..\\..\\x:/", at)).not.toMatch(/[\\/:.](?!csv$)/);
  });
});
