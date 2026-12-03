// Package taskstore is the in-memory task store used throughout the "REST
// Servers in Go" series, extended with attachments as in Part 7.
package taskstore

import (
	"fmt"
	"slices"
	"sync"
	"time"
)

type Attachment struct {
	Name     string
	Date     time.Time
	Contents string
}

type Task struct {
	ID          int
	Text        string
	Tags        []string
	Due         time.Time
	Attachments []*Attachment
}

// TaskStore is safe for concurrent use. It hands out copies, so callers can
// never mutate stored tasks behind the lock's back.
type TaskStore struct {
	mu     sync.Mutex
	tasks  map[int]Task
	nextID int
}

func New() *TaskStore { return &TaskStore{tasks: map[int]Task{}} }

func clone(t Task) Task {
	t.Tags = slices.Clone(t.Tags)
	atts := make([]*Attachment, len(t.Attachments))
	for i, a := range t.Attachments {
		c := *a
		atts[i] = &c
	}
	t.Attachments = atts
	return t
}

// CreateTask stores a new task and returns it with its assigned ID.
func (ts *TaskStore) CreateTask(text string, tags []string, due time.Time, attachments []*Attachment) Task {
	ts.mu.Lock()
	defer ts.mu.Unlock()
	t := clone(Task{ID: ts.nextID, Text: text, Tags: tags, Due: due, Attachments: attachments})
	if t.Tags == nil {
		t.Tags = []string{}
	}
	ts.tasks[t.ID] = t
	ts.nextID++
	return clone(t)
}

func (ts *TaskStore) GetTask(id int) (Task, error) {
	ts.mu.Lock()
	defer ts.mu.Unlock()
	t, ok := ts.tasks[id]
	if !ok {
		return Task{}, fmt.Errorf("task with id=%d not found", id)
	}
	return clone(t), nil
}

func (ts *TaskStore) DeleteTask(id int) error {
	ts.mu.Lock()
	defer ts.mu.Unlock()
	if _, ok := ts.tasks[id]; !ok {
		return fmt.Errorf("task with id=%d not found", id)
	}
	delete(ts.tasks, id)
	return nil
}

func (ts *TaskStore) DeleteAllTasks() {
	ts.mu.Lock()
	defer ts.mu.Unlock()
	ts.tasks = map[int]Task{}
}

// filter returns matching tasks sorted by ID, so results are deterministic.
func (ts *TaskStore) filter(keep func(Task) bool) []Task {
	ts.mu.Lock()
	defer ts.mu.Unlock()
	out := []Task{}
	for _, t := range ts.tasks {
		if keep(t) {
			out = append(out, clone(t))
		}
	}
	slices.SortFunc(out, func(a, b Task) int { return a.ID - b.ID })
	return out
}

func (ts *TaskStore) GetAllTasks() []Task {
	return ts.filter(func(Task) bool { return true })
}

func (ts *TaskStore) GetTasksByTag(tag string) []Task {
	return ts.filter(func(t Task) bool { return slices.Contains(t.Tags, tag) })
}

// GetTasksByDueDate matches the calendar day of Due in UTC.
func (ts *TaskStore) GetTasksByDueDate(year int, month time.Month, day int) []Task {
	return ts.filter(func(t Task) bool {
		y, m, d := t.Due.UTC().Date()
		return y == year && m == month && d == day
	})
}
