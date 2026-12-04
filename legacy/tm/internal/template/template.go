// Package template provides the shared Word report template.
package template

import _ "embed"

//go:embed Templates.docx
var document []byte

// Data returns a copy of the embedded template.
func Data() []byte {
	return append([]byte(nil), document...)
}
