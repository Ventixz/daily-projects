package taskstore

import (
	"sync"
	"testing"
	"time"
)

func TestCreateGetDelete(t *testing.T) {
	ts := New()
	due := time.Date(2026, 12, 3, 23, 30, 0, 0, time.FixedZone("UTC-2", -2*3600)) // Dec 4 01:30 UTC
	a := ts.CreateTask("a", []string{"go"}, due, []*Attachment{{Name: "f", Contents: "x"}})
	b := ts.CreateTask("b", nil, time.Date(2026, 12, 3, 0, 0, 0, 0, time.UTC), nil)
	if a.ID != 0 || b.ID != 1 || b.Tags == nil {
		t.Fatalf("ids/tags: %+v %+v", a, b)
	}
	if got := ts.GetTasksByTag("go"); len(got) != 1 || got[0].ID != 0 {
		t.Fatalf("by tag: %+v", got)
	}
	if got := ts.GetTasksByDueDate(2026, time.December, 4); len(got) != 1 || got[0].ID != 0 {
		t.Fatalf("due date is matched in UTC: %+v", got)
	}
	if err := ts.DeleteTask(0); err != nil {
		t.Fatal(err)
	}
	if _, err := ts.GetTask(0); err == nil {
		t.Fatal("deleted task still there")
	}
	if err := ts.DeleteTask(0); err == nil {
		t.Fatal("double delete succeeded")
	}
	ts.DeleteAllTasks()
	if len(ts.GetAllTasks()) != 0 {
		t.Fatal("DeleteAllTasks left tasks")
	}
}

func TestStoreHandsOutCopies(t *testing.T) {
	ts := New()
	tags := []string{"x"}
	att := &Attachment{Name: "orig"}
	ts.CreateTask("t", tags, time.Now(), []*Attachment{att})
	tags[0], att.Name = "mutated", "mutated" // caller's inputs
	got, _ := ts.GetTask(0)
	got.Tags[0], got.Attachments[0].Name = "mutated", "mutated" // returned values
	again, _ := ts.GetTask(0)
	if again.Tags[0] != "x" || again.Attachments[0].Name != "orig" {
		t.Fatalf("store was mutated from outside: %+v %+v", again, again.Attachments[0])
	}
}

func TestConcurrentUse(t *testing.T) {
	ts := New()
	var wg sync.WaitGroup
	for i := 0; i < 50; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			ts.CreateTask("t", []string{"c"}, time.Now(), nil)
			ts.GetTasksByTag("c")
		}()
	}
	wg.Wait()
	if n := len(ts.GetAllTasks()); n != 50 {
		t.Fatalf("got %d tasks", n)
	}
}
