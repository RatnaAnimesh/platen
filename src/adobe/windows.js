// Windows Script Host: carries questions to Photoshop or Illustrator, and their answers back.
var args = WScript.Arguments, app = null, question, answer, n;
var inside = new ActiveXObject("Scripting.FileSystemObject").OpenTextFile(args(1)).ReadAll();
while (!WScript.StdIn.AtEndOfStream) {
    question = WScript.StdIn.ReadLine();
    try {
        app = app || new ActiveXObject(args(0));
        answer = app.DoJavaScript(inside + "(" + question + ")");
    } catch (e) {
        n = e.number >>> 0;
        // Not installed, or it has been quit. Asking again would start it once more.
        if (!app || n == 0x800706BA || n == 0x800706BE || n == 0x80010108 || n == 0x80010007) WScript.Quit(1);
        answer = question.slice(0, question.indexOf(",") + 1) + '"ok":false,"error":"BUSY"}';
    }
    WScript.StdOut.WriteLine(answer);
}
