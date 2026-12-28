// node --test crates/app/src/features/browser/keyboard.test.mjs (Node 24, google-chrome)
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempDisposableSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

// A private DevTools pipe, not a debugging port or a connection to a running browser.
// dispatchKeyEvent produces real keyboard defaults and trusted events, unlike dispatchEvent.
async function page(t) {
  const profile = mkdtempDisposableSync(join(tmpdir(), "browser-keys-"));
  const chrome = spawn("google-chrome", [
    "--headless", "--log-level=3", "--disable-background-networking", "--no-first-run", "--remote-debugging-pipe",
    `--user-data-dir=${profile.path}`, "about:blank",
  ], { stdio: ["ignore", "ignore", "inherit", "pipe", "pipe"], env: { HOME: profile.path, PATH: process.env.PATH } });
  t.after(async () => {
    if (chrome.exitCode === null && chrome.signalCode === null) {
      const exited = once(chrome, "exit");
      chrome.stdio[3].write(JSON.stringify({ id: ++id, method: "Browser.close" }) + "\0");
      await exited;
      await messages.return();
    }
    profile.remove();
  });
  const messages = chrome.stdio[4].setEncoding("utf8")[Symbol.asyncIterator]();
  let buffer = "", id = 0, sessionId;
  async function send(method, params) {
    chrome.stdio[3].write(JSON.stringify({ id: ++id, method, params, sessionId }) + "\0");
    for (;;) {
      while (!buffer.includes("\0")) {
        const { done, value } = await messages.next();
        assert.ok(!done, "Chrome disconnected");
        buffer += value;
      }
      const end = buffer.indexOf("\0");
      const msg = JSON.parse(buffer.slice(0, end));
      buffer = buffer.slice(end + 1);
      if (msg.id !== id) continue;
      assert.ifError(msg.error);
      return msg.result;
    }
  }
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  ({ sessionId } = await send("Target.attachToTarget", { targetId, flatten: true }));
  const run = async expression => {
    const result = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    assert.ifError(result.exceptionDetails);
    return result.result.value;
  };
  const press = async (key, modifiers = 0) => {
    const code = key === "Escape" ? key : `Key${key.toUpperCase()}`;
    for (const type of ["keyDown", "keyUp"]) {
      const text = type === "keyDown" && key.length === 1 && !modifiers ? key : "";
      await send("Input.dispatchKeyEvent", { type, key, code, modifiers, text });
    }
  };
  return { run, press };
}

test("browser hints stay inside the page and consume their own keys", async t => {
  const { run, press } = await page(t);
  const source = file => readFileSync(new URL(file, import.meta.url), "utf8");
  const install = file => run(`(() => {\n${source("interactive.js")}${source(file)}})();`);
  await install("keyboard.js");
  const bind = keys => run(`dispatchEvent(new CustomEvent('gentle:hint-keys', {detail:${JSON.stringify(keys)}}))`);
  await bind(["ctrl-f"]);
  await run(`
    document.body.innerHTML = '<input id="field">' + '<button>go</button>'.repeat(9) +
      '<button disabled>x</button><button aria-disabled="true">x</button><button hidden>x</button>' +
      '<div style="opacity:0"><button>x</button></div><button style="position:fixed;left:-500px">x</button>' +
      '<button style="position:fixed;top:80px">x</button><div style="position:fixed;inset:70px 0 0"></div>';
    field.focus();
    window.events = [];
    window.ipc = { postMessage: m => events.push(m) };
    for (const type of ['keydown', 'keyup']) addEventListener(type, e => events.push(type + ':' + e.key), true);
    for (const [i, button] of [...document.querySelectorAll('button')].entries()) button.onclick = () => events.push(i);
    window.labels = () => [...document.querySelectorAll('*')].flatMap(el =>
      el.shadowRoot ? [...el.shadowRoot.children].filter(x => x.getClientRects().length).map(x => x.textContent) : []);
  `);
  await install("automation.js");
  await run('__gentleBrowser.run("test", "snapshot", [{}])');
  assert.match(await run('JSON.parse(__gentleBrowser.take("test")).ok.tree'), /button "go"/);
  const start = () => press("f", 2);
  for (const modifiers of [3, 6, 10]) {
    await press("f", modifiers);
    assert.deepEqual(await run("labels()"), []);
  }
  await run(`dispatchEvent(new KeyboardEvent('keydown', {key:'f', ctrlKey:true})); events.length = 0`);
  assert.deepEqual(await run("labels()"), []);
  await start();
  assert.deepEqual(await run("labels()"), ["AA", "AS", "AD", "AF", "AG", "AH", "AJ", "AK", "AL", "SA"]);
  await press("s");
  assert.equal(await run("labels().length"), 1);
  await start();
  assert.equal(await run("labels().length"), 10);
  await press("s");
  assert.equal(await run("labels().length"), 1);
  await press("a");
  assert.deepEqual(await run("[events, labels(), field.value]"), [[8], [], ""]);
  await start();
  await press("s");
  await bind(["ctrl-alt-y"]);
  await start();
  assert.deepEqual(await run("labels()"), ["SA"]);
  await press("y", 3);
  assert.equal(await run("labels().length"), 10);
  await bind(["ctrl-f"]);
  await press("a");
  await press("a");
  assert.ok(await run("document.activeElement === field && !field.value"));
  await start();
  await press("Escape");
  assert.deepEqual(await run("[document.activeElement === field, labels(), events]"), [true, [], [8]]);
  await start();
  await run("document.querySelector('button').disabled = true");
  await press("a");
  await press("s");
  assert.deepEqual(await run("[events, labels()]"), [[8], []]);
  await press("Escape");
  assert.deepEqual(await run("new Promise(resolve => setTimeout(() => resolve(events.sort()), 0))"),
    [8, "keydown:Escape", "keyup:Escape", "gentle:escape"].sort());

  await run(`
    const dialog = document.createElement('dialog');
    const host = document.createElement('div');
    dialog.append(host);
    document.body.append(dialog);
    const shadow = host.attachShadow({mode:'open'});
    shadow.innerHTML = '<button>Confirm</button>';
    shadow.firstChild.onclick = () => events.push('confirmed');
    dialog.showModal();
  `);
  await start();
  const aboveDialog = await run(`Array.from(document.querySelectorAll('*')).some(el =>
    el.shadowRoot?.textContent === 'A' && (dialog.contains(el) || el.matches(':popover-open')))`);
  assert.equal(aboveDialog, true, 'the hint must be visible above the modal');
  await press("a");
  assert.equal(await run("events.at(-1)"), "confirmed");
  await run("dialog.close()");

  await t.test("a narrow exposed edge still receives a clickable hint", async () => {
    await run(`
      events.length = 0;
      document.body.innerHTML = '<button style="position:fixed;top:20px;left:0;width:400px;height:40px">Go</button>' +
        '<div style="position:fixed;top:0;left:30px;width:400px;height:100px;background:white"></div>';
      document.querySelector('button').onclick = () => events.push('go');
    `);
    assert.equal(await run("document.elementFromPoint(15, 40).tagName"), "BUTTON");
    await start();
    const hints = await run("labels()");
    await press("a");
    assert.deepEqual([hints, await run("events")], [["A"], ["go"]]);
  });

  await t.test("a readonly text field receives its click", async () => {
    await run(`
      events.length = 0;
      document.body.innerHTML = '<input readonly value="Choose">';
      document.querySelector('input').onclick = () => events.push('choose');
    `);
    await start();
    await press("a");
    assert.deepEqual(await run("[events, document.activeElement.value, labels()]"), [["choose"], "Choose", []]);
  });

  await t.test("platform shortcuts use GPUI's platform key names", async () => {
    for (const platform of ["super", "win", "cmd"]) {
      await bind([`${platform}-y`]);
      await press("y", 4);
      assert.deepEqual(await run("labels()"), ["A"], platform);
      await press("Escape");
    }
  });

  await t.test("a bare shortcut can still select its own hint letter", async () => {
    await bind(["a"]);
    await run("events.length = 0");
    await press("a");
    await press("a");
    assert.deepEqual(await run("[events, labels()]"), [["choose"], []]);
  });

  await t.test("reloading the shortcut releases the default and supports unbinding", async () => {
    await bind(["ctrl-alt-y"]);
    await start();
    assert.deepEqual(await run("labels()"), []);
    await press("y", 3);
    assert.deepEqual(await run("labels()"), ["A"]);
    await press("Escape");
    await bind([]);
    await press("y", 3);
    assert.deepEqual(await run("labels()"), []);
  });
});
