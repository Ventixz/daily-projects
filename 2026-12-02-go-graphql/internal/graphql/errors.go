package graphql

import "strings"

// Error is a GraphQL error as it appears in the response's "errors" list.
type Error struct {
	Message    string         `json:"message"`
	Locations  []Location     `json:"locations,omitempty"`
	Path       []any          `json:"path,omitempty"`
	Extensions map[string]any `json:"extensions,omitempty"`
}

func (e *Error) Error() string { return e.Message }

// Errors is a list of GraphQL errors that also satisfies error.
type Errors []*Error

func (es Errors) Error() string {
	msgs := make([]string, len(es))
	for i, e := range es {
		msgs[i] = e.Message
	}
	return strings.Join(msgs, "; ")
}

func errAt(loc Location, msg string) *Error {
	return &Error{Message: msg, Locations: []Location{loc}}
}
