use framework "Foundation"
use scripting additions

on run argv
	set input to current application's NSFileHandle's fileHandleWithStandardInput()
	set output to current application's NSFileHandle's fileHandleWithStandardOutput()
	repeat
		set question to ""
		repeat until question ends with linefeed
			set part to input's availableData()
			if (part's |length|()) as integer is 0 then return
			set question to question & ((current application's NSString's alloc()'s initWithData:part encoding:4) as text)
		end repeat
		try
			set answer to evaluate((item 1 of argv) & "(" & question & ")")
			-- An app may no longer do this for itself while another one is in front.
			if question contains "\"app.open\"" then come_forward()
		on error number n
			if n is not -1743 and not alive() then return
			set reason to "BUSY"
			if n is -1743 then set reason to "DENIED"
			set answer to (text 1 thru (offset of "," in question) of question) & "\"ok\":false,\"error\":\"" & reason & "\"}"
		end try
		set answer to current application's NSString's stringWithString:(answer & linefeed)
		output's writeData:(answer's dataUsingEncoding:4)
	end repeat
end run
