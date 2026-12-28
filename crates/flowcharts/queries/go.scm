; What the Go frontend looks up in a file. Everything is found in one pass, in source order,
; including inside code that did not parse.

(package_clause (package_identifier) @package)
(import_spec) @import

; Containers: a call belongs to the innermost one. Function literals get no chart of their own.
(function_declaration) @function
(method_declaration) @function
(func_literal) @closure

(call_expression) @call
; `Map[int](x)` parses as a conversion to a generic type.
(type_conversion_expression type: (generic_type)) @call

(ERROR) @error
(MISSING) @error
