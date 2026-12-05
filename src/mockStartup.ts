// Stand-in for the startup programs of the computer, used only when the
// user interface runs in a plain browser during development.
import type { Backend, StartupEntry, StartupList } from "./api";

type Row = [name: string, publisher: string, command: string, scope: "user" | "machine", source: "run" | "run32" | "folder" | "service", enabled: boolean, lock: StartupEntry["lock"]];

const ROWS: Row[] = [
  ["카카오톡", "Kakao Corp.", '"C:\\Program Files\\Kakao\\KakaoTalk\\KakaoTalk.exe" -bystartup', "user", "run", true, null],
  ["Steam", "Valve Corporation", '"C:\\Program Files (x86)\\Steam\\steam.exe" -silent', "user", "run", false, null],
  ["Discord", "Discord Inc.", '"C:\\Users\\user\\AppData\\Local\\Discord\\Update.exe" --processStart Discord.exe', "user", "run", true, null],
  ["Microsoft OneDrive", "Microsoft Corporation", '"C:\\Program Files\\Microsoft OneDrive\\OneDrive.exe" /background', "user", "run", true, null],
  ["Microsoft Teams", "Microsoft Corporation", '"C:\\Users\\user\\AppData\\Local\\Microsoft\\WindowsApps\\ms-teams.exe" msteams:system-initiated', "user", "run", false, null],
  ["Epic Games Launcher", "Epic Games, Inc.", '"C:\\Program Files\\Epic Games\\Launcher\\Portal\\Binaries\\Win64\\EpicGamesLauncher.exe" -silent', "user", "run", true, null],
  ["updater_x64.exe", "", "C:\\Users\\user\\AppData\\Roaming\\Updater\\updater_x64.exe", "user", "run", true, null],
  ["sync-notes.vbs", "", "C:\\Users\\user\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\sync-notes.vbs", "user", "folder", true, null],
  ["V3 Lite", "AhnLab, Inc.", '"C:\\Program Files\\AhnLab\\V3Lite40\\V3LTray.exe"', "user", "run", true, null],
  ["Windows Security notification icon", "Microsoft Corporation", "C:\\WINDOWS\\system32\\SecurityHealthSystray.exe", "machine", "run", true, "system"],
  ["Realtek HD Audio Universal Service", "Realtek Semiconductor", '"C:\\WINDOWS\\System32\\DriverStore\\FileRepository\\realtekservice.inf_amd64\\RtkAudUService64.exe" -background', "machine", "run", false, "system"],
  ["AnySign4PC", "Hancom Secure Inc.", '"C:\\Program Files (x86)\\SoftForum\\XecureWeb\\AnySign\\dll\\AnySign4PC.exe"', "machine", "run32", true, null],
  ["nProtect Online Security", "INCA Internet Co., Ltd.", "C:\\Program Files (x86)\\INCAInternet\\nProtect Online Security\\nossvc.exe", "machine", "service", true, null],
  ["Intel® Graphics Software", "Intel Corporation", "C:\\Program Files\\Intel\\IntelGraphicsSoftware.exe", "machine", "run32", false, null],
];

export function mockStartup(): Pick<Backend, "startupList" | "startupSet" | "startupUndo" | "startupOffMany" | "startupOnMany"> {
  const entries: StartupEntry[] = ROWS.map(([name, publisher, command, scope, source, enabled, lock], index) => ({
    id: `${scope}/${source}/${index}`,
    name,
    publisher,
    command,
    path: /"([^"]+)"/.exec(command)?.[1] ?? command.split(" --")[0],
    scope,
    source,
    admin: scope === "machine",
    enabled,
    lock,
    changed: false,
  }));
  // The state each changed entry had before, oldest change first.
  const changes: { id: string; enabled: boolean }[] = [];
  const list = (): StartupList => {
    const shown = entries.map((entry) => ({ ...entry, changed: changes.find((change) => change.id === entry.id)?.enabled === !entry.enabled }));
    return { entries: shown, changes: shown.filter((entry) => entry.changed).length, undoable: changes.length > 0 };
  };
  const set = async (id: string, enabled: boolean) => {
    const entry = entries.find((other) => other.id === id);
    if (!entry) throw "missing";
    if (entry.lock) throw "locked";
    if (entry.admin) await new Promise((done) => setTimeout(done, 400));
    // Stands for a declined request for administrator rights.
    if (entry.name.startsWith("Intel")) throw "declined";
    if (entry.enabled !== enabled) {
      changes.push({ id, enabled: entry.enabled });
      entry.enabled = enabled;
    }
  };
  const many = async (ids: string[], enabled: boolean) => {
    const outcome = { done: [] as string[], changed: [] as string[], failed: [] as string[], declined: [] as string[] };
    for (const id of ids) {
      const was = entries.find((entry) => entry.id === id)?.enabled;
      await set(id, enabled).then(
        () => {
          outcome.done.push(id);
          if (was !== enabled) outcome.changed.push(id);
        },
        (why) => (why === "declined" ? outcome.declined : outcome.failed).push(id),
      );
    }
    return { list: list(), ...outcome };
  };
  const undo = (ids: string[] | null) => {
    const picked = changes.filter((change) => ids === null || ids.includes(change.id));
    for (const change of [...picked].reverse()) {
      const entry = entries.find((other) => other.id === change.id);
      if (entry) entry.enabled = change.enabled;
    }
    const left = changes.filter((change) => !picked.includes(change));
    changes.length = 0;
    changes.push(...left);
    return { list: list(), restored: picked.length, kept: 0, failed: 0, left: [] };
  };
  return {
    startupList: async () => list(),
    startupOffMany: async (ids) => many(ids, false),
    startupOnMany: async (ids) => many(ids, true),
    startupSet: async (id, enabled) => {
      await set(id, enabled);
      return list();
    },
    startupUndo: async () => undo(null),
  };
}
