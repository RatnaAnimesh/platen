// Runs inside Photoshop or Illustrator, once per question, and answers as the ArtCraft editors do.
// Adobe's JavaScript is from 1999: no JSON, no indexOf on lists, no const.
(function (ask) {
    var p = ask.params, photo = app.name.indexOf("Photoshop") >= 0;

    // Everything but plain letters is escaped, so no code page on the way can spoil a name.
    function text(s) {
        var out = '"', i, c;
        s = String(s);
        for (i = 0; i < s.length; i++) {
            c = s.charCodeAt(i);
            out += c < 32 || c > 126 || c == 34 || c == 92 ? "\\u" + ("000" + c.toString(16)).slice(-4) : s.charAt(i);
        }
        return out + '"';
    }

    // Work without dialogs, and leave that setting as it was.
    function quietly(work) {
        var key = photo ? "displayDialogs" : "userInteractionLevel", was = app[key];
        app[key] = photo ? DialogModes.NO : UserInteractionLevel.DONTDISPLAYALERTS;
        try {
            return work();
        } finally {
            app[key] = was;
        }
    }

    function id(name) {
        return stringIDToTypeID(name);
    }

    function about(what) {
        var r = new ActionReference();
        r.putEnumerated(id(what), id("ordinal"), id("targetEnum"));
        return executeActionGet(r);
    }

    function number(from, key) {
        try {
            return from.getDouble(id(key));
        } catch (e) {
            return from.getUnitDoubleValue(id(key));
        }
    }

    // Neither app counts its changes. Photoshop numbers the steps in its history. Illustrator has nothing
    // like that, but what one changes is what is selected, so a description of that tells.
    function revision(d) {
        var seen = [], left = 100, i, h, n = 5381;
        var plain = ["typename", "name", "geometricBounds", "visibleBounds", "opacity", "hidden", "blendingMode",
            "filled", "stroked", "strokeWidth", "contents", "size", "red", "green", "blue", "cyan", "magenta", "yellow",
            "black", "gray", "tint", "angle", "rampPoint", "anchor", "leftDirection", "rightDirection"];
        var inner = ["fillColor", "strokeColor", "characterAttributes", "spot", "gradient", "color"];
        var lists = ["pageItems", "pathItems", "pathPoints", "gradientStops"];
        function get(o, key) {
            try {
                return o[key];
            } catch (e) {} // not every object has every one of them
        }
        function describe(o) {
            var k, j, v;
            if (left-- <= 0) return;
            for (k = 0; k < plain.length; k++) seen.push(get(o, plain[k]));
            for (k = 0; k < inner.length; k++) if (v = get(o, inner[k])) describe(v);
            for (k = 0; k < lists.length; k++) {
                v = get(o, lists[k]);
                for (j = 0; v && j < v.length && left > 0; j++) describe(v[j]);
            }
        }
        for (i = 0; i < d.layers.length && i < 50; i++) seen.push(d.layers[i].visible);
        if (photo) {
            h = about("historyState");
            try {
                seen.push(h.getInteger(id("ID")));
            } catch (e) {
                seen.push(h.getInteger(id("itemIndex")), d.historyStates.length, d.activeHistoryState.name);
            }
        } else {
            seen.push(d.pageItems.length, d.visibleBounds);
            for (i = 0; i < d.textFrames.length && i < 50; i++) seen.push(d.textFrames[i].contents);
            h = d.selection;
            if (h && h.typename) describe(h); // words being typed
            else for (i = 0; h && i < h.length && left > 0; i++) describe(h[i]);
        }
        seen = seen.join("|");
        for (i = 0; i < seen.length; i++) n = (n * 33 ^ seen.charCodeAt(i)) >>> 0;
        return n;
    }

    function png(d, path) {
        var o, b;
        if (photo) {
            o = new PNGSaveOptions();
            o.compression = 1;
            d.saveAs(new File(path), o, true, Extension.LOWERCASE); // as a copy: the document stays as it is
        } else {
            b = d.artboards[d.artboards.getActiveArtboardIndex()].artboardRect;
            o = new ExportOptionsPNG24();
            o.antiAliasing = o.artBoardClipping = o.transparency = true;
            o.horizontalScale = o.verticalScale = Math.min(776, 100 * p.width / (b[2] - b[0]));
            d.exportFile(new File(path), ExportType.PNG24, o);
        }
    }

    function smart(group) {
        for (var i = 0, l, found; i < group.layers.length; i++) {
            l = group.layers[i];
            if (l.typename == "LayerSet") {
                if (found = smart(l)) return found;
            } else if (l.kind == LayerKind.SMARTOBJECT && (!p.layer || l.name.toLowerCase() == p.layer.toLowerCase())) {
                return l;
            }
        }
    }

    var can = {
        "document.inspect": function () {
            var d, path;
            if (!app.documents.length) return "null";
            d = app.activeDocument;
            try {
                path = d.fullName.fsName;
            } catch (e) {
                return "null"; // never saved, so not one of ours
            }
            return '{"path":' + text(path) + ',"revision":' + revision(d) + ',"dirty":' + !d.saved + "}";
        },
        "app.open": function () {
            app.open(new File(p.path));
            try {
                BridgeTalk.bringToFront(BridgeTalk.appName);
            } catch (e) {}
            return "null";
        },
        "app.save": function () {
            quietly(function () { png(app.activeDocument, p.path); });
            return "null";
        },
        "document.new": function () {
            quietly(function () {
                var d, o, was;
                if (photo) {
                    d = app.documents.add(new UnitValue(p.px[0], "px"), new UnitValue(p.px[1], "px"), p.dpi, p.name,
                        NewDocumentMode.RGB, DocumentFill.TRANSPARENT, 1, BitsPerChannelType.EIGHT, "sRGB IEC61966-2.1");
                    was = app.preferences.maximizeCompatibility;
                    app.preferences.maximizeCompatibility = QueryStateType.ALWAYS;
                    try {
                        d.saveAs(new File(p.path), new PhotoshopSaveOptions());
                    } finally {
                        app.preferences.maximizeCompatibility = was;
                    }
                } else {
                    d = app.documents.add(DocumentColorSpace.RGB, p.points[0], p.points[1]);
                    o = new IllustratorSaveOptions();
                    o.pdfCompatible = true;
                    d.saveAs(new File(p.path), o);
                }
            });
            return "null";
        },
        // Filling a mockup takes two steps: the design must be made exactly as large as what it replaces.
        "mockup.open": function () {
            return quietly(function () {
                var d = app.open(new File(p.path)), l = smart(d), more, size, dpi = 72;
                if (!l) {
                    d.close(SaveOptions.DONOTSAVECHANGES);
                    throw new Error("there is no smart object to put a design in");
                }
                d.activeLayer = l;
                more = about("layer").getObjectValue(id("smartObjectMore"));
                size = more.getObjectValue(id("size"));
                try {
                    dpi = number(more, "resolution");
                } catch (e) {}
                return "[" + number(size, "width") + "," + number(size, "height") + "," + dpi + "]";
            });
        },
        "mockup.fill": function () {
            quietly(function () {
                // By name: the person may have clicked on work of their own, and this one closes without saving.
                var d = app.documents.getByName(p.name), o = new ActionDescriptor();
                app.activeDocument = d;
                try {
                    o.putPath(id("null"), new File(p.design));
                    executeAction(id("placedLayerReplaceContents"), o, DialogModes.NO);
                    png(d, p.out);
                } finally {
                    d.close(SaveOptions.DONOTSAVECHANGES);
                }
            });
            return "null";
        }
    };
    try {
        return '{"id":' + ask.id + ',"ok":true,"result":' + can[ask.method]() + "}";
    } catch (e) {
        return '{"id":' + ask.id + ',"ok":false,"error":' + text(e.message || e) + "}";
    }
})
