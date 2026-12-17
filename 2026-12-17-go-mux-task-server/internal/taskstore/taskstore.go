// Package taskstore is the in-memory task store the REST server sits on.
// It knows nothing about HTTP; every method is safe for concurrent use.
package taskstore

import (
	"errors"
	"slices"
	"sync"
	"time"
)

// Task is one to-do item. Due keeps the UTC offset the client sent, so the
// calendar day a task is due on is the day the client meant (see DueOn).
type Task struct {
	ID   int       `json:"id"`
	Text string    `json:"text"`
	Tags []string  `json:"tags"`
	Due  time.Time `json:"due"`
}

// ErrNotFound is returned for an id that isn't in the store.
var ErrNotFound = errors.New("task not found")

// Store holds tasks in a map keyed by id. IDs start at 1 and are never
// reused, even after DeleteAll, so a stale id can't silently point at a
// different task.
type Store struct {
	mu     sync.RWMutex
	tasks  map[int]Task
	nextID int
}

// New returns an empty store.
func New() *Store {
	return &Store{tasks: make(map[int]Task), nextID: 1}
}

// clone copies a task so callers can't reach the store's tag slice.
func clone(t Task) Task {
	t.Tags = slices.Clone(t.Tags)
	if t.Tags == nil {
		t.Tags = []string{}
	}
	return t
}

// Create adds a task and returns its id.
func (s *Store) Create(text string, tags []string, due time.Time) int {
	s.mu.Lock()
	defer s.mu.Unlock()
	id := s.nextID
	s.nextID++
	s.tasks[id] = clone(Task{ID: id, Text: text, Tags: tags, Due: due})
	return id
}

// Get returns the task with the given id.
func (s *Store) Get(id int) (Task, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()
	t, ok := s.tasks[id]
	if !ok {
		return Task{}, ErrNotFound
	}
	return clone(t), nil
}

// Delete removes the task with the given id.
func (s *Store) Delete(id int) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if _, ok := s.tasks[id]; !ok {
		return ErrNotFound
	}
	delete(s.tasks, id)
	return nil
}

// DeleteAll removes every task. IDs keep counting from where they were.
func (s *Store) DeleteAll() {
	s.mu.Lock()
	defer s.mu.Unlock()
	clear(s.tasks)
}

// filter returns copies of the tasks that keep accepts, sorted by id so
// responses are stable (map order in Go is deliberately random).
func (s *Store) filter(keep func(Task) bool) []Task {
	s.mu.RLock()
	defer s.mu.RUnlock()
	out := make([]Task, 0, len(s.tasks))
	for _, t := range s.tasks {
		if keep(t) {
			out = append(out, clone(t))
		}
	}
	slices.SortFunc(out, func(a, b Task) int { return a.ID - b.ID })
	return out
}

// All returns every task, sorted by id.
func (s *Store) All() []Task {
	return s.filter(func(Task) bool { return true })
}

// ByTag returns the tasks carrying tag (exact, case-sensitive match).
func (s *Store) ByTag(tag string) []Task {
	return s.filter(func(t Task) bool { return slices.Contains(t.Tags, tag) })
}

// DueOn returns the tasks due on the given calendar day. The day is read
// in each task's own offset: "2026-12-18T01:00:00+05:00" is due on the
// 18th even though it is still the 17th in UTC.
func (s *Store) DueOn(year int, month time.Month, day int) []Task {
	return s.filter(func(t Task) bool {
		y, m, d := t.Due.Date()
		return y == year && m == month && d == day
	})
}
