// Installed at document start only on a browser card. No hint state, key or
// action crosses IPC; the page's ordinary unused Escape is still relayed below.
const alphabet = "ASDFGHJKL";
let overlay;
let matches = [];
let prefix = "";

function cancel() {
	overlay?.remove();
	overlay = null;
	matches = [];
	prefix = "";
}

function parent(el) {
	return el.assignedSlot || el.parentElement || el.getRootNode().host;
}

function targetPoint(el) {
	if (!el.isConnected || el.matches(":disabled") || typeof el.click !== "function") return;
	if (!interactive(el, role(el)) && !el.onclick) return;
	const style = getComputedStyle(el);
	if (style.visibility !== "visible" || style.pointerEvents === "none") return;
	for (let node = el; node; node = parent(node)) {
		if (node.matches('[inert], [aria-disabled="true" i]') || Number(getComputedStyle(node).opacity) === 0) return;
	}
	// Use the exposed part of a wrapped or partially clipped control. Hit-test
	// from the document, not just its shadow root: a sibling may cover the host.
	const rects = el.getClientRects();
	for (const rect of rects) {
		const left = Math.max(0, rect.left), right = Math.min(innerWidth, rect.right);
		const top = Math.max(0, rect.top), bottom = Math.min(innerHeight, rect.bottom);
		if (left >= right || top >= bottom) continue;
		// Probe just inside each edge too: a percentage inset can skip
		// the entire exposed strip on a wide or tall control.
		const dx = Math.min(.5, 1 / (right - left)), dy = Math.min(.5, 1 / (bottom - top));
		for (const [u, v] of [
			[.5, .5], [.1, .1], [.9, .1], [.1, .9], [.9, .9],
			[dx, .5], [1 - dx, .5], [.5, dy], [.5, 1 - dy],
			[dx, dy], [1 - dx, dy], [dx, 1 - dy], [1 - dx, 1 - dy],
		]) {
			const x = left + u * (right - left), y = top + v * (bottom - top);
			let hit = document.elementFromPoint(x, y);
			while (hit?.shadowRoot?.elementFromPoint) {
				const child = hit.shadowRoot.elementFromPoint(x, y);
				if (!child || hit === child) break;
				hit = child;
			}
			for (; hit; hit = parent(hit)) {
				if (hit === el) return { x, y, left, right, top, bottom, rects };
				if (interactive(hit, role(hit)) || hit.onclick) break;
			}
		}
	}
}

function collect(root) {
	for (const el of root.querySelectorAll("*")) {
		const point = targetPoint(el);
		if (point) matches.push({ el, ...point });
		if (el.shadowRoot) collect(el.shadowRoot);
	}
}

function overlap(a, b) {
	return Math.max(0, Math.min(a.right, b.right) - Math.max(a.left, b.left)) *
		Math.max(0, Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top));
}

function placeLabels() {
	// Measure after opening the popover. Batch the reads before positioning;
	// filtering only removes labels, so the surviving codes never jump.
	const sizes = matches.map(({ label }) => label.getBoundingClientRect());
	const viewport = overlay.getBoundingClientRect();
	// Protect every line of wrapped text, not just the fragment we hit.
	const obstacles = matches.flatMap(({ rects }) => [...rects]);
	const placed = [];
	matches.forEach((target, i) => {
		const { width, height } = sizes[i];
		const { x, y, left, right, top, bottom } = target;
		const gap = 2;
		const above = top - height - gap, below = bottom + gap;
		const before = left - width - gap, after = right + gap;
		const cx = x - width / 2, cy = y - height / 2;
		let best, least = Infinity;
		function consider(px, py) {
			const l = Math.max(0, Math.min(px, viewport.width - width));
			const t = Math.max(0, Math.min(py, viewport.height - height));
			const box = { left: l, top: t, right: l + width, bottom: t + height };
			// If space runs out, keep codes distinct and minimize occlusion.
			let cost = overlap(box, target);
			for (const other of placed) {
				cost += overlap(box, other) * 4;
				if (cost >= least) return;
			}
			for (const rect of obstacles) {
				cost += overlap(box, rect);
				if (cost >= least) return;
			}
			best = box;
			least = cost;
		}
		// Anchor to the hit-tested fragment, not the center of the whole
		// element. Try the corners too for tight rows and viewport edges.
		for (const [px, py] of [
			[cx, above], [cx, below], [before, cy], [after, cy],
			[left, above], [right - width, above], [left, below], [right - width, below],
			[before, top], [after, top], [before, bottom - height], [after, bottom - height],
		]) {
			consider(px, py);
			if (!least) break;
		}
		// A toolbar against an edge may need staggered lanes. Keep the
		// badge aligned with its icon and limit how far it can travel.
		for (let lane = 1; least && lane <= 4; lane++) {
			const dx = lane * (width + gap), dy = lane * (height + gap);
			if (above >= dy) consider(cx, above - dy);
			if (least && below + dy + height <= viewport.height) consider(cx, below + dy);
			if (least && before >= dx) consider(before - dx, cy);
			if (least && after + dx + width <= viewport.width) consider(after + dx, cy);
		}
		placed.push(best);
		target.label.style.left = `${best.left}px`;
		target.label.style.top = `${best.top}px`;
	});
}

function start() {
	cancel();
	collect(document);
	if (!matches.length) return;
	// Equal-length base-nine labels are prefix-free, even across a power of nine.
	let width = 1;
	while (alphabet.length ** width < matches.length) width++;
	overlay = document.createElement("div");
	overlay.setAttribute("aria-hidden", "true");
	overlay.style.cssText = "all:initial!important;position:fixed!important;inset:0!important;" +
		"pointer-events:none!important;z-index:2147483647!important;overflow:hidden!important";
	const root = overlay.attachShadow({ mode: "open" });
	matches.forEach((match, index) => {
		let code = "";
		for (let i = 0; i < width; i++) {
			code = alphabet[index % alphabet.length] + code;
			index = Math.floor(index / alphabet.length);
		}
		const label = document.createElement("span");
		label.textContent = code;
		label.style.cssText = "position:absolute;background:Highlight;color:HighlightText;" +
			"font:bold 13px/18px monospace;padding:0 3px;border-radius:4px;pointer-events:none";
		root.append(label);
		match.label = label;
		match.code = code;
	});
	// A z-index alone cannot put hints above a modal dialog. Manual
	// popovers leave focus and the page's own open popovers alone.
	overlay.setAttribute("popover", "manual");
	document.documentElement.append(overlay);
	overlay.showPopover?.();
	placeLabels();
}

function choose(key) {
	prefix += key.toUpperCase();
	matches = matches.filter(({ label, code }) => {
		if (code.startsWith(prefix)) return true;
		label.remove();
		return false;
	});
	if (!matches.length) return cancel();
	const { el, code } = matches[0];
	if (code !== prefix) return;
	cancel();
	if (!targetPoint(el)) return;
	// Role and onclick targets may not be focusable. Keep tabindex until
	// blur: removing it immediately can send the next key back to the body.
	if (el.tabIndex < 0 && !el.hasAttribute("tabindex") && !el.isContentEditable) {
		el.tabIndex = -1;
		const restore = () => {
			if (el.getAttribute("tabindex") === "-1") el.removeAttribute("tabindex");
		};
		el.addEventListener("blur", restore, { once: true });
		el.focus({ preventScroll: true });
		if (!el.matches(":focus")) {
			el.removeEventListener("blur", restore);
			restore();
		}
	} else {
		el.focus({ preventScroll: true });
	}
	const textField = el.matches("textarea") ||
		(el.matches("input") && /^(text|search|email|url|tel|password|number)$/.test(el.type));
	if (el.isContentEditable || (textField && !el.readOnly)) return;
	if (targetPoint(el)) el.click();
}

let shortcuts = new Set();
addEventListener("gentle:hint-keys", ({ detail }) => {
	// GPUI spells the DOM Meta modifier differently on each platform.
	if (Array.isArray(detail)) shortcuts = new Set(detail.map(key => key.replace(/\b(super|win)-/, "cmd-")));
});

function shortcutKey(event) {
	const key = event.key === " " ? "space" : event.key.toLowerCase().replace(/^arrow/, "");
	return (event.ctrlKey ? "ctrl-" : "") + (event.altKey ? "alt-" : "") +
		(event.metaKey ? "cmd-" : "") + (event.shiftKey ? "shift-" : "") + key;
}

// Capture before page listeners. Keep swallowing repeats and the matching
// release even after activation moved focus to a text field.
const held = new Set();
function consume(event) {
	event.preventDefault();
	event.stopImmediatePropagation();
}
addEventListener("keydown", event => {
	if (!event.isTrusted || event.isComposing) return;
	const modified = event.ctrlKey || event.altKey || event.metaKey || event.shiftKey;
	const shortcut = (!overlay || (modified && event.key !== "Escape")) && shortcuts.has(shortcutKey(event));
	if (!shortcut && !overlay && !(event.repeat && held.has(event.code))) return;
	consume(event);
	held.add(event.code);
	if (event.repeat) return;
	if (shortcut) start();
	else if (event.key === "Escape") cancel();
	else if (event.key.length === 1 && !event.ctrlKey && !event.altKey && !event.metaKey) choose(event.key);
}, true);
addEventListener("keyup", event => {
	if (event.isTrusted && held.delete(event.code)) consume(event);
}, true);
addEventListener("blur", () => {
	held.clear();
	cancel();
});
addEventListener("pointerdown", cancel, true);
addEventListener("scroll", cancel, true);
addEventListener("resize", cancel);
addEventListener("pagehide", cancel);

addEventListener("keydown", event => {
	if (event.key === "Escape" && !event.isComposing) {
		setTimeout(() => {
			if (!event.defaultPrevented && window.ipc) window.ipc.postMessage("gentle:escape");
		});
	}
});
