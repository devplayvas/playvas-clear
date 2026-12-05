// Exercises a release build the way a user would: installs the previous
// release, installs the new one over it, removes files, switches a startup
// program, uninstalls a program, and uninstalls the application. All of it is
// real, so it runs on disposable machines only.
// Usage: node release-test.mjs <folder of the previous installer> <folder of the new installer>
import { execFileSync, spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

if (process.env.GITHUB_ACTIONS !== "true" || process.env.RUNNER_ENVIRONMENT !== "github-hosted") {
  console.error("this changes the computer it runs on; it only runs on disposable machines");
  process.exit(2);
}

const [previousDir, currentDir] = process.argv.slice(2);
const version = JSON.parse(fs.readFileSync("package.json", "utf8")).version;
const installerIn = (dir, wanted = "") => path.resolve(dir, fs.readdirSync(dir).find((name) => name.endsWith("-setup.exe") && name.includes(wanted)));
const data = path.join(process.env.APPDATA, "com.playvas.clear");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
let failures = 0;

function check(what, passed, detail = "") {
  console.log(`${passed ? "ok   " : "WRONG"} ${what}${passed || detail === "" ? "" : `: ${typeof detail === "string" ? detail : JSON.stringify(detail)}`}`);
  if (!passed) failures += 1;
}

async function until(what, limit = 30_000) {
  for (const end = Date.now() + limit; Date.now() < end; await sleep(200)) {
    const found = await what();
    if (found) return found;
  }
  return null;
}

const powershell = (script) => execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", `$ErrorActionPreference='Stop'; ${script}`], { encoding: "utf8" }).trim();
const json = (script) => JSON.parse(powershell(`ConvertTo-Json -Compress -InputObject @(${script})`) || "[]");
const UNINSTALL = "HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKLM:\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*";
const registered = () => json(`Get-ItemProperty '${UNINSTALL}' -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq 'PlayvasClear' } | Select-Object DisplayVersion,InstallLocation,UninstallString`);
const silently = (file) => spawnSync(file, ["/S"], { timeout: 120_000 }).status;

const WINDOWS = `
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int g, uint f);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
}
'@
$h = [W]::FindWindow('PlayvasClearWindow', [NullString]::Value)
`;
const windowState = () =>
  JSON.parse(powershell(`${WINDOWS} $r = New-Object W+R; [void][W]::GetWindowRect($h, [ref]$r); ConvertTo-Json -Compress @{ found = ($h -ne [IntPtr]::Zero); visible = [W]::IsWindowVisible($h); zoomed = [W]::IsZoomed($h); iconic = [W]::IsIconic($h); area = "$($r.L) $($r.T) $($r.Rt) $($r.B)" }`));

/** Starts the installed application and connects to its window. */
async function start(exe) {
  const app = spawn(exe, [], { stdio: "ignore" });
  app.ended = new Promise((resolve) => app.on("exit", resolve));
  const page = await until(async () => {
    try {
      return (await (await fetch("http://127.0.0.1:9333/json")).json()).find((target) => target.type === "page" && target.url.includes("tauri"));
    } catch {
      return null;
    }
  }, 60_000);
  if (!page) {
    console.log("exit code:", app.exitCode, "window:", JSON.stringify(windowState()));
    console.log(powershell("Get-CimInstance Win32_Process | Where-Object { $_.Name -in 'playvas-clear.exe','msedgewebview2.exe' } | ForEach-Object { $_.CommandLine } | Out-String -Width 2000"));
    console.log(await fetch("http://127.0.0.1:9333/json").then((answer) => answer.text(), String));
    if (fs.existsSync(path.join(data, "errors.log"))) console.log(fs.readFileSync(path.join(data, "errors.log"), "utf8"));
    throw new Error("the window cannot be reached");
  }
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => ((socket.onopen = resolve), (socket.onerror = reject)));
  const waiting = new Map();
  let last = 0;
  socket.onmessage = (event) => {
    const message = JSON.parse(event.data);
    waiting.get(message.id)?.(message);
    waiting.delete(message.id);
  };
  const evaluate = async (expression) => {
    const id = ++last;
    socket.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } }));
    const answer = await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error(`no answer to ${expression.slice(0, 80)}`)), 120_000);
      waiting.set(id, (message) => (clearTimeout(timer), resolve(message)));
    });
    if (answer.result?.exceptionDetails) throw new Error(answer.result.exceptionDetails.exception?.value ?? answer.result.exceptionDetails.exception?.description ?? "failed");
    return answer.result.result.value;
  };
  const invoke = (command, args = {}) => evaluate(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`);
  await until(() => evaluate("Boolean(window.__TAURI_INTERNALS__ && document.querySelector('.side a'))"));
  return { app, evaluate, invoke, kill: async () => (execFileSync("taskkill", ["/F", "/PID", String(app.pid)]), await app.ended, await sleep(1500)) };
}

/** Closes the window the way its user would. */
async function close(running) {
  powershell(`${WINDOWS} [void][W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)`);
  const ended = await Promise.race([running.app.ended.then(() => true), sleep(15_000).then(() => false)]);
  check("closing the window ends the application", ended);
  if (!ended) await running.kill();
  await sleep(1500);
}

const cache = path.join(process.env.LOCALAPPDATA, "D3DSCache");
const fill = (count) => {
  fs.mkdirSync(path.join(cache, "test"), { recursive: true });
  for (let at = 0; at < count; at += 1) fs.writeFileSync(path.join(cache, "test", `f${at}`), "0123456789");
};
const left = () => (fs.existsSync(path.join(cache, "test")) ? fs.readdirSync(path.join(cache, "test")).length : 0);
async function cleanCache(running) {
  const scan = await running.invoke("cleanup_scan");
  const item = scan.items.find((found) => found.id === "shader.cache");
  const location = item.locations.find((found) => found.path.endsWith("D3DSCache"));
  await running.invoke("cleanup_run", { scan: scan.scan, selection: [{ rule: "shader.cache", locations: [location.index] }] });
}

async function main() {
  // Installing over the previous release.
  check("the previous release installs", silently(installerIn(previousDir)) === 0);
  check("the previous release is registered", registered()[0]?.DisplayVersion === "0.5.0", registered());
  check("the new release installs over it", silently(installerIn(currentDir, `_${version}_`)) === 0);
  const entries = registered();
  check("exactly one release is registered, the new one", entries.length === 1 && entries[0].DisplayVersion === version, entries);
  const home = entries[0].InstallLocation.replaceAll('"', "");
  const exe = path.join(home, "playvas-clear.exe");
  check("it lies in Program Files", home.toLowerCase().startsWith(process.env.ProgramFiles.toLowerCase()) && fs.existsSync(exe), home);
  const binary = fs.readFileSync(exe);
  check("it is not a laboratory build", !binary.includes("PLAYVAS-CLEAR-LAB-BUILD-MARK"));

  // Lets this test reach the window. An environment variable would not do:
  // it is ignored for a process with administrator rights.
  powershell(`foreach ($hive in 'HKLM:', 'HKCU:') { $key = "$hive\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments"; New-Item -Force $key | Out-Null; Set-ItemProperty $key 'playvas-clear.exe' '--remote-debugging-port=9333 --remote-allow-origins=*' }`);

  // A single instance.
  let running = await start(exe);
  check("the window is shown", (await until(() => (windowState().visible ? true : null))) === true, windowState());
  check("it knows its version", (await running.invoke("about")).version === version);
  powershell(`${WINDOWS} [void][W]::ShowWindow($h, 6)`);
  check("the window is minimized", windowState().iconic);
  const second = spawn(exe, [], { stdio: "ignore" });
  const ended = await Promise.race([new Promise((resolve) => second.on("exit", () => resolve(true))), sleep(15_000).then(() => false)]);
  check("a second start ends at once", ended);
  check("the first one keeps running", running.app.exitCode === null);
  check("a second start brings the window back", !windowState().iconic, windowState());

  // Size and place of the window.
  powershell(`${WINDOWS} [void][W]::SetWindowPos($h, [IntPtr]::Zero, 20, 30, 1010, 660, 4)`);
  const placed = windowState().area;
  await close(running);
  running = await start(exe);
  check("size and place of the window are kept", windowState().area === placed, `${windowState().area}, not ${placed}`);
  powershell(`${WINDOWS} [void][W]::ShowWindow($h, 3)`);
  await close(running);
  running = await start(exe);
  check("a maximized window opens maximized", (await until(() => (windowState().zoomed ? true : null), 5000)) === true, windowState());
  powershell(`${WINDOWS} [void][W]::ShowWindow($h, 9)`);
  check("and goes back to the size it had", windowState().area === placed, `${windowState().area}, not ${placed}`);
  await close(running);
  fs.writeFileSync(path.join(data, "placement.json"), '{"left":9000,"top":9000,"right":10000,"bottom":9700,"maximized":false}');
  running = await start(exe);
  const [x, y] = windowState().area.split(" ").map(Number);
  check("a window is never placed where no screen is", x < 8000 && y < 8000, windowState());

  // Removing, and being cut off while removing.
  fill(50);
  fs.writeFileSync(path.join(process.env.USERPROFILE, "Documents", "keep.docx"), "kept");
  await cleanCache(running);
  const entry = await until(async () => (await running.invoke("history")).entries[0]);
  check("a removal is in the history", entry?.removed_files >= 50 && !entry.interrupted && entry.recorded, entry);
  check("the files are gone", left() === 0, String(left()));
  check("nothing else is", fs.existsSync(path.join(process.env.USERPROFILE, "Documents", "keep.docx")));
  check("no ledger is left", !fs.readdirSync(data).some((name) => name.startsWith("removal-")));
  const many = 30_000;
  fill(many);
  await cleanCache(running);
  await until(() => (left() < many - 500 ? true : null));
  await running.kill();
  const remaining = left();
  check("the removal was cut off in the middle", remaining > 0 && remaining < many, String(remaining));
  running = await start(exe);
  const cut = (await running.invoke("history")).entries[0];
  check("what it had removed is in the history", cut?.interrupted === true && Math.abs(cut.removed_files - (many - remaining)) <= 1, { told: cut?.removed_files, gone: many - remaining });
  fs.rmSync(path.join(cache, "test"), { recursive: true, force: true });

  // A damaged history.
  fs.appendFileSync(path.join(data, "history.jsonl"), Buffer.from([0x7b, 0xff, 0xfe, 0x0a]));
  const damaged = await running.invoke("history");
  check("a damaged entry is told and does not hide the others", damaged.damaged === 1 && damaged.entries.length === 2, damaged);

  // An error of a screen is written down.
  await running.evaluate("void Promise.reject(new Error('release test'))");
  check("an error is written down", (await until(() => (fs.existsSync(path.join(data, "errors.log")) && fs.readFileSync(path.join(data, "errors.log"), "utf8").includes("release test") ? true : null), 5000)) === true);

  // A startup program of all users.
  const folder = path.join(process.env.ProgramFiles, "Release Test");
  powershell(`
    New-Item -ItemType Directory -Force '${folder}' | Out-Null
    Add-Type -OutputType WindowsApplication -OutputAssembly '${folder}\\uninstall.exe' -TypeDefinition 'class P { static void Main() { System.Threading.Thread.Sleep(700); Microsoft.Win32.RegistryKey.OpenBaseKey(Microsoft.Win32.RegistryHive.LocalMachine, Microsoft.Win32.RegistryView.Registry64).DeleteSubKeyTree(@"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Release Test"); } }'
    Set-ItemProperty 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run' 'Release Test' '"${folder}\\uninstall.exe"'
    New-Item 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Release Test' | Out-Null
    Set-ItemProperty 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Release Test' DisplayName 'Release Test'
    Set-ItemProperty 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Release Test' UninstallString '"${folder}\\uninstall.exe"'`);
  const approved = () => powershell(`$v = Get-ItemProperty 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run' -ErrorAction SilentlyContinue; if ($v -and $v.'Release Test') { $v.'Release Test'[0] } else { 'none' }`);
  const program = (list) => list.entries.find((found) => found.id.startsWith("machine/run/") && found.command.includes("Release Test"));
  const listed = program(await running.invoke("startup_list"));
  check("the startup program is listed and not locked", listed && !listed.lock && listed.enabled, listed);
  const off = program(await running.invoke("startup_set", { id: listed.id, enabled: false }));
  check("it is switched off with administrator rights", off?.enabled === false && approved() === "3", approved());
  const undone = await running.invoke("startup_undo");
  check("that is taken back", undone.restored === 1 && approved() === "none", approved());

  // A program.
  const programs = await running.invoke("programs_list");
  const test = programs.programs.find((found) => found.name === "Release Test");
  check("the program is listed and not locked", test && !test.lock, test);
  await running.invoke("programs_uninstall", { revision: programs.revision, id: test.id, confirmed: [] });
  check("the program is uninstalled", (await until(() => running.invoke("programs_gone", { id: test.id }))) === true);
  await close(running);

  // Uninstalling.
  check("the application uninstalls", silently(path.join(home, "uninstall.exe")) === 0);
  check("its files are gone", (await until(() => (fs.existsSync(exe) ? null : true))) === true);
  check("it is no longer registered", (await until(() => (registered().length === 0 ? true : null))) === true, registered());
}

try {
  await main();
} catch (error) {
  check("the test runs to its end", false, error.stack ?? String(error));
}
console.log(failures === 0 ? "PASS" : `FAIL: ${failures}`);
process.exit(failures === 0 ? 0 : 1);
