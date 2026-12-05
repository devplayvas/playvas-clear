// Stand-in for the installed programs of the computer, used only when the
// user interface runs in a plain browser during development.
import type { Backend, Program } from "./api";

type Row = [name: string, publisher: string, version: string, installed: string | null, megabytes: number | null, command: string | null, scope: "user" | "machine", lock: Program["lock"]];

const GUID = "{7B1F2A3C-0000-4D5E-9ABC-1234567890AB}";
const ROWS: Row[] = [
  ["League of Legends", "Riot Games, Inc.", "16.23", "2026-03-02", 39171, '"C:\\Riot Games\\Riot Client\\RiotClientServices.exe" --uninstall-product=league_of_legends', "user", null],
  ["Blender", "Blender Foundation", "5.1.0", "2026-10-11", 914, `msiexec /x ${GUID}`, "machine", null],
  ["Google Chrome", "Google LLC", "151.0.7412.88", "2026-01-14", 519, '"C:\\Program Files\\Google\\Chrome\\Application\\151.0.7412.88\\Installer\\setup.exe" --uninstall --system-level', "machine", null],
  ["카카오톡", "Kakao Corp.", "4.6.2.4720", "2026-11-18", null, '"C:\\Program Files (x86)\\Kakao\\KakaoTalk\\uninstall.exe"', "machine", null],
  ["Steam", "Valve Corporation", "2.10.91.91", null, null, "C:\\Program Files (x86)\\Steam\\uninstall.exe", "machine", null],
  ["Telegram Desktop", "Telegram FZ-LLC", "6.3.2", "2026-11-20", 201, '"C:\\Users\\user\\AppData\\Roaming\\Telegram Desktop\\unins000.exe"', "user", null],
  ["Microsoft Visual Studio Code (User)", "Microsoft Corporation", "1.107.0", "2026-11-22", 1012, '"C:\\Users\\user\\AppData\\Local\\Programs\\Microsoft VS Code\\unins000.exe"', "user", null],
  ["반디캠", "Bandicam Company", "8.2.1.2530", "2026-06-07", 97, '"C:\\Program Files\\Bandicam\\uninstall.exe"', "machine", null],
  ["Notepad++ (64-bit x64)", "Notepad++ Team", "8.9.1", "2026-09-30", 18, '"C:\\Program Files\\Notepad++\\uninstall.exe"', "machine", null],
  ["Node.js", "Node.js Foundation", "24.22.1", "2026-10-21", 104, `msiexec /x ${GUID}`, "machine", null],
  ["팟플레이어-64비트", "Kakao Corp.", "251118", null, null, '"C:\\Program Files\\DAUM\\PotPlayer\\uninstall.exe"', "machine", null],
  ["Git", "The Git Development Community", "2.52.0", "2026-10-21", 335, '"C:\\Program Files\\Git\\unins000.exe"', "machine", null],
  ["NVIDIA App 11.0.9.585", "NVIDIA Corporation", "11.0.9.585", "2026-11-03", null, '"C:\\Windows\\SysWOW64\\RunDll32.EXE" "C:\\Program Files\\NVIDIA Corporation\\Installer2\\InstallerCore\\NVI2.DLL",UninstallPackage Display.NvApp', "machine", "unclear"],
  ["Microsoft Edge", "Microsoft Corporation", "143.0.3650.66", "2026-11-26", null, null, "machine", "none"],
  ["V3 Lite", "AhnLab, Inc.", "4.0.38", "2026-02-11", 412, '"C:\\Program Files\\AhnLab\\V3Lite40\\Uninst.exe"', "machine", "security"],
  ["AnySign4PC 1.1.5.0", "Hancom Secure Inc.", "1.1.5.0", "2026-08-19", 46, '"C:\\Program Files (x86)\\SoftForum\\XecureWeb\\AnySign\\dll\\uninstall.exe"', "machine", null],
  ["nProtect Online Security V1.0(PFS)", "INCA Internet Co., Ltd.", "", "2026-08-19", null, '"C:\\Program Files (x86)\\INCAInternet UnInstall\\nProtect Online Security\\nProtectUninstaller.exe"', "machine", null],
  ["스마트공동인증", "DreamSecurity Co., Ltd", "", null, 31, "C:\\Program Files (x86)\\DreamSecurity\\SmartCert\\SmartCert_Uninstall.exe", "machine", null],
  ["Microsoft Visual C++ v14 Redistributable (x64) - 14.51.36247", "Microsoft Corporation", "14.51.36247.0", "2026-10-02", 23, '"C:\\ProgramData\\Package Cache\\vc\\VC_redist.x64.exe" /uninstall', "machine", "system"],
  ["Microsoft Windows Desktop Runtime - 9.0.3 (x64)", "Microsoft Corporation", "9.0.3.34613", "2026-04-15", 217, '"C:\\ProgramData\\Package Cache\\rt\\windowsdesktop-runtime-9.0.3-win-x64.exe" /uninstall', "machine", "system"],
  ["Realtek Audio Driver", "Realtek Semiconductor Corp.", "6.0.9652.1", "2026-01-05", 68, '"C:\\Program Files (x86)\\InstallShield Installation Information\\Realtek\\Setup.exe" -runfromtemp -l0x0012 -removeonly', "machine", "system"],
  ["Intel(R) Management Engine Components", "Intel Corporation", "2513.7.5.0", "2026-01-05", 154, '"C:\\ProgramData\\Package Cache\\me\\SetupME.exe" /uninstall', "machine", "system"],
];

export function mockPrograms(): Pick<Backend, "programsList" | "programsUninstall" | "programsGone"> {
  let revision = 0;
  let programs: Program[] = ROWS.map(([name, publisher, version, installed, megabytes, command, scope, lock], index) => ({
    id: `${scope}/${index}`,
    name,
    publisher,
    version,
    installed,
    size: megabytes === null ? null : megabytes * 1048576,
    location: /"([A-Z]:\\[^"]+)\\[^\\"]+"/.exec(command ?? "")?.[1] ?? null,
    folder: /^"?([A-Z]:\\[^"]*?)\\[^\\"]+\.exe/i.exec(command ?? "")?.[1] ?? null,
    command,
    scope,
    synced: name === "Git" || name.startsWith("Telegram"),
    recommended: /^AnySign4PC/.test(name) ? "certificate" : /^nProtect Online/.test(name) ? "keyboard" : /^스마트공동/.test(name) ? "certificate" : null,
    running: /^AnySign4PC|^nProtect/.test(name),
    personal: /카카오톡|Telegram|Chrome|Steam/.test(name),
    lock,
  }));
  return {
    programsList: async () => ({ revision: ++revision, programs }),
    programsUninstall: async (asked, id, confirmed) => {
      if (asked !== revision) throw "changed";
      const program = programs.find((other) => other.id === id);
      if (!program) throw "missing";
      if (program.lock) throw "locked";
      if (program.synced && !confirmed.includes("synced")) throw "unconfirmed";
      if (program.personal && !confirmed.includes("personal")) throw "unconfirmed";
      if (program.name === "Node.js") throw "declined";
      // The uninstaller of Steam is cancelled, to show that outcome.
      if (program.name !== "Steam") setTimeout(() => (programs = programs.filter((other) => other.id !== id)), 1500);
    },
    programsGone: async (id) => !programs.some((other) => other.id === id),
  };
}
