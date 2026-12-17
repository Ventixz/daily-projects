package taskstore

import (
	"errors"
	"sync"
	"testing"
	"time"
)

func mustParse(t *testing.T, s string) time.Time {
	t.Helper()
	tm, err := time.Parse(time.RFC3339, s)
	if err != nil {
		t.Fatal(err)
	}
	return tm
}

func TestCreateGetDelete(t *testing.T) {
	s := New()
	due := mustParse(t, "2026-12-20T09:00:00Z")
	id := s.Create("buy milk", []string{"home"}, due)
	if id != 1 {
		t.Fatalf("first id = %d, want 1", id)
	}
	got, err := s.Get(id)
	if err != nil {
		t.Fatal(err)
	}
	if got.Text != "buy milk" || got.Tags[0] != "home" || !got.Due.Equal(due) || got.ID != 1 {
		t.Fatalf("got %+v", got)
	}
	if err := s.Delete(id); err != nil {
		t.Fatal(err)
	}
	if _, err := s.Get(id); !errors.Is(err, ErrNotFound) {
		t.Fatalf("Get after delete: %v", err)
	}
	if err := s.Delete(id); !errors.Is(err, ErrNotFound) {
		t.Fatalf("second Delete: %v", err)
	}
}

func TestIDsNotReusedAfterDeleteAll(t *testing.T) {
	s := New()
	s.Create("a", nil, time.Time{})
	s.Create("b", nil, time.Time{})
	s.DeleteAll()
	if n := len(s.All()); n != 0 {
		t.Fatalf("%d tasks after DeleteAll", n)
	}
	if id := s.Create("c", nil, time.Time{}); id != 3 {
		t.Fatalf("id after DeleteAll = %d, want 3", id)
	}
}

func TestCallersCannotMutateStoredTags(t *testing.T) {
	s := New()
	in := []string{"x"}
	id := s.Create("t", in, time.Time{})
	in[0] = "changed-by-caller"
	got, _ := s.Get(id)
	got.Tags[0] = "changed-by-reader"
	again, _ := s.Get(id)
	if again.Tags[0] != "x" {
		t.Fatalf("stored tag changed to %q", again.Tags[0])
	}
}

func TestNilTagsComeBackEmpty(t *testing.T) {
	s := New()
	id := s.Create("t", nil, time.Time{})
	got, _ := s.Get(id)
	if got.Tags == nil {
		t.Fatal("Tags is nil; JSON would say null instead of []")
	}
}

func TestAllSortedAndByTag(t *testing.T) {
	s := New()
	for i := 0; i < 50; i++ {
		tags := []string{"odd"}
		if i%2 == 0 {
			tags = []string{"even", "Even"}
		}
		s.Create("t", tags, time.Time{})
	}
	all := s.All()
	for i, task := range all {
		if task.ID != i+1 {
			t.Fatalf("All()[%d].ID = %d", i, task.ID)
		}
	}
	if n := len(s.ByTag("even")); n != 25 {
		t.Fatalf("ByTag(even) = %d", n)
	}
	if n := len(s.ByTag("EVEN")); n != 0 {
		t.Fatalf("tags should be case-sensitive, got %d", n)
	}
	if n := len(s.ByTag("ev")); n != 0 {
		t.Fatalf("tags should match exactly, got %d", n)
	}
}

func TestDueOnUsesTheTasksOwnOffset(t *testing.T) {
	s := New()
	// 01:00 on the 18th in +05:00 is 20:00 on the 17th in UTC.
	east := s.Create("east", nil, mustParse(t, "2026-12-18T01:00:00+05:00"))
	// 23:30 on the 17th in -08:00 is 07:30 on the 18th in UTC.
	west := s.Create("west", nil, mustParse(t, "2026-12-17T23:30:00-08:00"))

	on17 := s.DueOn(2026, time.December, 17)
	on18 := s.DueOn(2026, time.December, 18)
	if len(on17) != 1 || on17[0].ID != west {
		t.Fatalf("due on 17th: %+v", on17)
	}
	if len(on18) != 1 || on18[0].ID != east {
		t.Fatalf("due on 18th: %+v", on18)
	}
}

func TestConcurrentUse(t *testing.T) {
	s := New()
	var wg sync.WaitGroup
	ids := make(chan int, 400)
	for g := 0; g < 8; g++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for i := 0; i < 50; i++ {
				id := s.Create("t", []string{"x"}, time.Time{})
				ids <- id
				s.Get(id)
				s.ByTag("x")
				s.All()
				if i%5 == 0 {
					s.Delete(id)
				}
			}
		}()
	}
	wg.Wait()
	close(ids)
	seen := map[int]bool{}
	for id := range ids {
		if seen[id] {
			t.Fatalf("id %d handed out twice", id)
		}
		seen[id] = true
	}
	if len(seen) != 400 {
		t.Fatalf("%d ids, want 400", len(seen))
	}
	if n := len(s.All()); n != 400-80 {
		t.Fatalf("%d tasks left, want 320", n)
	}
}
