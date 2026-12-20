// As much of Photoshop and Illustrator as inside.jsx uses, for the tests. FAKE is the folder with state.js in it.
var disk, S, app, doc;
if (typeof ObjC != "undefined") {
    ObjC["import"]("Foundation"); // Windows takes the bare word for a mistake
    disk = {
        read: function (p) { return $.NSString.stringWithContentsOfFileEncodingError(p, 4, null).js; },
        write: function (p, s) { $(s).writeToFileAtomicallyEncodingError(p, true, 4, null); },
        there: function (p) { return $.NSFileManager.defaultManager.fileExistsAtPath(p); },
        copy: function (a, b) { $.NSFileManager.defaultManager.copyItemAtPathToPathError(a, b, null); }
    };
    // Adobe's JavaScript has none of these.
    JSON = undefined;
    Array.prototype.indexOf = Array.prototype.map = Array.prototype.forEach = String.prototype.trim = undefined;
} else {
    disk = {
        fs: new ActiveXObject("Scripting.FileSystemObject"),
        read: function (p) { var f = this.fs.OpenTextFile(p), s = f.ReadAll(); f.Close(); return s; },
        write: function (p, s) { var f = this.fs.CreateTextFile(p, true); f.Write(s); f.Close(); },
        there: function (p) { return this.fs.FileExists(p); },
        copy: function (a, b) { this.fs.CopyFile(a, b); }
    };
}
S = eval("(" + disk.read(FAKE + "/state.js") + ")");
if (S.busy) throw new Error("busy");

function log(s) {
    var p = FAKE + "/log.txt";
    // Windows would write other letters in the code page of the country.
    s = s.replace(/[^ -~]/g, function (c) { return "<" + c.charCodeAt(0).toString(16) + ">"; });
    disk.write(p, (disk.there(p) ? disk.read(p) : "") + s + "\n");
}
function File(p) { this.fsName = p; }
function UnitValue(n, unit) { this.toString = function () { return n + unit; }; }
function PNGSaveOptions() { this.kind = "png"; }
function PhotoshopSaveOptions() { this.kind = "psd"; }
function IllustratorSaveOptions() { this.kind = "ai"; }
function ExportOptionsPNG24() { this.kind = "png24"; }
function ActionReference() { this.putEnumerated = function (what) { this.what = what; }; }
function ActionDescriptor() { this.putPath = function (key, file) { this.file = file; }; }
function stringIDToTypeID(s) { return s; }
function executeActionGet(r) {
    if (r.what == "historyState") return { getInteger: function (k) { if (k != "ID") throw new Error(k); return S.step; } };
    var size = { getDouble: function (k) { return k == "width" ? 300 : 200; } };
    return {
        getObjectValue: function (k) { return k == "size" ? size : this; },
        getDouble: function () { throw new Error("it has a unit"); },
        getUnitDoubleValue: function () { return 144; }
    };
}
function executeAction(what, o) {
    log(what + " in " + app.activeDocument.name);
    disk.copy(o.file.fsName, FAKE + "/placed.png");
}
var DialogModes = { NO: "no dialogs" }, UserInteractionLevel = { DONTDISPLAYALERTS: "no dialogs" };
var Extension = { LOWERCASE: 2 }, ExportType = { PNG24: "png24" }, NewDocumentMode = { RGB: "rgb" };
var DocumentFill = { TRANSPARENT: "clear" }, BitsPerChannelType = { EIGHT: 8 }, DocumentColorSpace = { RGB: "rgb" };
var LayerKind = { SMARTOBJECT: 17, NORMAL: 1 }, SaveOptions = { DONOTSAVECHANGES: "unsaved" };
var QueryStateType = { ALWAYS: "always" };
var BridgeTalk = { appName: "fake", bringToFront: function (n) { log("front " + n); } };

function save(file, o, copy) {
    if ((app.displayDialogs || app.userInteractionLevel) != "no dialogs") throw new Error("a dialog would be open now");
    log("save " + o.kind + (copy ? " copy" : "") + (o.pdfCompatible ? " pdf" : "") +
        (o.kind == "psd" ? " " + app.preferences.maximizeCompatibility : "") +
        (o.horizontalScale ? " " + o.horizontalScale + "%" : ""));
    disk.copy(FAKE + "/page.png", file.fsName);
}
doc = {
    name: S.path && S.path.replace(/^.*[\\\/]/, ""),
    fullName: S.path ? new File(S.path) : undefined, // the real ones complain about a document never saved
    saved: S.saved,
    layers: [
        { typename: "ArtLayer", kind: 1, name: "Paper", visible: S.shown },
        { typename: "LayerSet", name: "Group", visible: true, layers: [{ kind: 17, name: "Front", typename: "ArtLayer" }] }
    ],
    pageItems: [1, 2],
    textFrames: [{ contents: "caf\u00e9" }],
    visibleBounds: [0, 100, 200, 0],
    selection: [{
        typename: "GroupItem",
        pageItems: [{ typename: "PathItem", fillColor: { typename: "RGBColor", red: S.step, green: 0, blue: 0 } }]
    }],
    artboards: { 0: { artboardRect: [0, 100, 200, 0] }, getActiveArtboardIndex: function () { return 0; } },
    saveAs: save,
    exportFile: function (file, type, o) { save(file, o, true); },
    close: function (how) { log("close " + this.name + " " + how); }
};
app = {
    name: "Adobe " + S.app,
    activeDocument: doc,
    preferences: { maximizeCompatibility: "ask" },
    documents: {
        length: S.none ? 0 : 1,
        add: function () { log("new " + Array.prototype.slice.call(arguments).join(" ")); return doc; },
        getByName: function (n) { log("find " + (n == S.mockup)); return { name: n, saveAs: save, close: doc.close }; }
    },
    open: function (file) { log("open " + file.fsName); return doc; }
};
app[S.app == "Photoshop" ? "displayDialogs" : "userInteractionLevel"] = "as it was";
