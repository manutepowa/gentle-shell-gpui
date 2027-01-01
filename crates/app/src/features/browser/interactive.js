// Shared by the snapshot and keyboard scripts inside their respective closures.
const INPUT_ROLES = {
	button: "button", submit: "button", reset: "button", image: "button",
	checkbox: "checkbox", radio: "radio", range: "slider", search: "searchbox",
};
function role(el) {
	const explicit = el.getAttribute("role");
	if (explicit) return explicit.split(" ")[0];
	const tag = el.tagName.toLowerCase();
	switch (tag) {
		case "a": return el.hasAttribute("href") ? "link" : null;
		case "button": case "summary": return "button";
		case "input": return INPUT_ROLES[(el.type || "text").toLowerCase()] || "textbox";
		case "textarea": return "textbox";
		case "select": return el.multiple ? "listbox" : "combobox";
		case "option": return "option";
		case "img": return "img";
		case "h1": case "h2": case "h3": case "h4": case "h5": case "h6": return "heading";
		case "nav": return "navigation";
		case "main": return "main";
		case "dialog": return "dialog";
		case "form": return "form";
		case "table": return "table";
		case "li": return "listitem";
	}
	if (el.isContentEditable && el.getAttribute("contenteditable") !== null) return "textbox";
	return null;
}


const INTERACTIVE = new Set([
	"button", "link", "textbox", "checkbox", "radio", "combobox", "listbox", "option", "menuitem",
	"menuitemcheckbox", "menuitemradio", "tab", "switch", "slider", "searchbox", "spinbutton", "treeitem",
]);

function interactive(el, r) {
	if (r && INTERACTIVE.has(r)) return true;
	if (el.hasAttribute("onclick")) return true;
	const tab = el.getAttribute("tabindex");
	return tab !== null && Number(tab) >= 0;
}
