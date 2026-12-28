; What the Python frontend looks up in a file. Everything is found in one pass, in source
; order, including inside code that did not parse.

; Containers: qualnames and name lookup follow their nesting.
(function_definition) @function
(class_definition) @class

(call) @call

(import_statement) @import
(import_from_statement) @import.from

(ERROR) @error
(MISSING) @error
