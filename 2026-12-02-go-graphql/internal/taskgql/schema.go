// Package taskgql exposes the task store as a GraphQL API. Its schema, in
// SDL, is:
//
//	scalar Time
//
//	type Attachment { name: String!  date: Time!  contents: String! }
//	type Task {
//	  id: ID!  text: String!  tags: [String!]!  due: Time!  attachments: [Attachment!]!
//	}
//	input NewAttachment { name: String!  date: Time!  contents: String! }
//	input NewTask {
//	  text: String!  tags: [String!] = []  due: Time!  attachments: [NewAttachment!] = []
//	}
//	type Query {
//	  getAllTasks: [Task!]!
//	  getTask(id: ID!): Task
//	  getTasksByTag(tag: String!): [Task!]!
//	  getTasksByDue(due: Time!): [Task!]!
//	}
//	type Mutation {
//	  createTask(input: NewTask!): Task!
//	  deleteTask(id: ID!): Boolean!
//	  deleteAllTasks: Boolean!
//	}
package taskgql

import (
	"context"
	"fmt"
	"strconv"
	"strings"
	"time"

	"gqltasks/internal/graphql"
	"gqltasks/internal/taskstore"
)

// Time is an RFC 3339 timestamp, e.g. "2026-12-02T09:00:00Z".
var Time = &graphql.Scalar{
	Name:        "Time",
	Description: "An RFC 3339 date-time string, such as \"2026-12-02T09:00:00Z\".",
	SpecifiedBy: "https://www.rfc-editor.org/rfc/rfc3339",
	Serialize: func(v any) (any, error) {
		t, ok := v.(time.Time)
		if !ok {
			return nil, fmt.Errorf("Time cannot represent value: %v", v)
		}
		return t.Format(time.RFC3339Nano), nil
	},
	ParseValue: func(v any) (any, error) {
		s, ok := v.(string)
		if !ok {
			return nil, fmt.Errorf("Time must be an RFC 3339 string")
		}
		return parseTime(s)
	},
	ParseLiteral: func(v *graphql.Value) (any, error) {
		if v.Kind != graphql.StringValue {
			return nil, fmt.Errorf("Time must be an RFC 3339 string")
		}
		return parseTime(v.Raw)
	},
}

func parseTime(s string) (time.Time, error) {
	t, err := time.Parse(time.RFC3339Nano, s)
	if err != nil {
		return time.Time{}, fmt.Errorf("Time cannot represent %q: expected RFC 3339, like \"2026-12-02T09:00:00Z\"", s)
	}
	return t, nil
}

func parseID(v any) (int, error) {
	s, _ := v.(string)
	id, err := strconv.Atoi(s)
	if err != nil || id < 0 {
		return 0, fmt.Errorf("invalid task id %q", s)
	}
	return id, nil
}

// NewSchema builds the GraphQL schema over a task store.
func NewSchema(store *taskstore.TaskStore) (*graphql.Schema, error) {
	attachment := &graphql.Object{Name: "Attachment", Description: "A file attached to a task.", Fields: []*graphql.FieldDef{
		{Name: "name", Type: graphql.NonNullOf(graphql.String)},
		{Name: "date", Type: graphql.NonNullOf(Time)},
		{Name: "contents", Type: graphql.NonNullOf(graphql.String)},
	}}
	task := &graphql.Object{Name: "Task", Description: "A task in the to-do list.", Fields: []*graphql.FieldDef{
		{Name: "id", Type: graphql.NonNullOf(graphql.ID)},
		{Name: "text", Type: graphql.NonNullOf(graphql.String)},
		{Name: "tags", Type: graphql.NonNullOf(graphql.ListOf(graphql.NonNullOf(graphql.String)))},
		{Name: "due", Type: graphql.NonNullOf(Time)},
		{Name: "attachments", Type: graphql.NonNullOf(graphql.ListOf(graphql.NonNullOf(attachment)))},
	}}
	newAttachment := &graphql.InputObject{Name: "NewAttachment", Fields: []*graphql.InputValue{
		{Name: "name", Type: graphql.NonNullOf(graphql.String)},
		{Name: "date", Type: graphql.NonNullOf(Time)},
		{Name: "contents", Type: graphql.NonNullOf(graphql.String)},
	}}
	newTask := &graphql.InputObject{Name: "NewTask", Description: "The fields of a task to create.", Fields: []*graphql.InputValue{
		{Name: "text", Type: graphql.NonNullOf(graphql.String)},
		{Name: "tags", Type: graphql.ListOf(graphql.NonNullOf(graphql.String)), Default: []any{}, HasDefault: true},
		{Name: "due", Type: graphql.NonNullOf(Time)},
		{Name: "attachments", Type: graphql.ListOf(graphql.NonNullOf(newAttachment)), Default: []any{}, HasDefault: true},
	}}
	taskList := graphql.NonNullOf(graphql.ListOf(graphql.NonNullOf(task)))

	query := &graphql.Object{Name: "Query", Fields: []*graphql.FieldDef{
		{Name: "getAllTasks", Type: taskList, Description: "Every task, ordered by id.",
			Resolve: func(context.Context, graphql.ResolveParams) (any, error) { return store.GetAllTasks(), nil }},
		{Name: "getTask", Type: task, Description: "One task by id; null with an error if it does not exist.",
			Args: []*graphql.InputValue{{Name: "id", Type: graphql.NonNullOf(graphql.ID)}},
			Resolve: func(_ context.Context, p graphql.ResolveParams) (any, error) {
				id, err := parseID(p.Args["id"])
				if err != nil {
					return nil, err
				}
				t, err := store.GetTask(id)
				if err != nil {
					return nil, err
				}
				return t, nil
			}},
		{Name: "getTasksByTag", Type: taskList,
			Args: []*graphql.InputValue{{Name: "tag", Type: graphql.NonNullOf(graphql.String)}},
			Resolve: func(_ context.Context, p graphql.ResolveParams) (any, error) {
				return store.GetTasksByTag(p.Args["tag"].(string)), nil
			}},
		{Name: "getTasksByDue", Type: taskList, Description: "Tasks due on the same UTC calendar day as `due`.",
			Args: []*graphql.InputValue{{Name: "due", Type: graphql.NonNullOf(Time)}},
			Resolve: func(_ context.Context, p graphql.ResolveParams) (any, error) {
				y, m, d := p.Args["due"].(time.Time).UTC().Date()
				return store.GetTasksByDueDate(y, m, d), nil
			}},
	}}

	mutation := &graphql.Object{Name: "Mutation", Fields: []*graphql.FieldDef{
		{Name: "createTask", Type: graphql.NonNullOf(task),
			Args: []*graphql.InputValue{{Name: "input", Type: graphql.NonNullOf(newTask)}},
			Resolve: func(_ context.Context, p graphql.ResolveParams) (any, error) {
				in := p.Args["input"].(map[string]any)
				text := in["text"].(string)
				if strings.TrimSpace(text) == "" {
					return nil, fmt.Errorf("task text must not be empty")
				}
				var tags []string
				if raw, ok := in["tags"].([]any); ok {
					for _, t := range raw {
						tags = append(tags, t.(string))
					}
				}
				var atts []*taskstore.Attachment
				if raw, ok := in["attachments"].([]any); ok {
					for _, a := range raw {
						m := a.(map[string]any)
						atts = append(atts, &taskstore.Attachment{
							Name: m["name"].(string), Date: m["date"].(time.Time), Contents: m["contents"].(string),
						})
					}
				}
				return store.CreateTask(text, tags, in["due"].(time.Time), atts), nil
			}},
		{Name: "deleteTask", Type: graphql.NonNullOf(graphql.Boolean),
			Args: []*graphql.InputValue{{Name: "id", Type: graphql.NonNullOf(graphql.ID)}},
			Resolve: func(_ context.Context, p graphql.ResolveParams) (any, error) {
				id, err := parseID(p.Args["id"])
				if err != nil {
					return nil, err
				}
				if err := store.DeleteTask(id); err != nil {
					return nil, err
				}
				return true, nil
			}},
		{Name: "deleteAllTasks", Type: graphql.NonNullOf(graphql.Boolean),
			Resolve: func(context.Context, graphql.ResolveParams) (any, error) {
				store.DeleteAllTasks()
				return true, nil
			}},
	}}

	s, err := graphql.NewSchema(query, mutation)
	if err != nil {
		return nil, err
	}
	s.MaxDepth = 10
	s.MaxFields = 2000
	return s, nil
}
