package main

import (
	"testing"
	"time"
)

func TestPlaceVcallRingsEachDeviceOnce(t *testing.T) {
	s := NewStore()

	inv, _ := s.PlaceVcall("bob", "alice-mac", "Mac", Invite{From: "alice", MeetingID: newMeetingID()})
	if inv.CreatedAt.IsZero() {
		t.Fatal("CreatedAt not set")
	}

	// Each of bob's devices gets it, once.
	for _, device := range []string{"bob-phone", "bob-mac"} {
		got := s.PendingInvites("bob", device)
		if len(got) != 1 || got[0].MeetingID != inv.MeetingID {
			t.Fatalf("%s: PendingInvites = %+v, want one invite with meetingId %q", device, got, inv.MeetingID)
		}
		if got := s.PendingInvites("bob", device); len(got) != 0 {
			t.Fatalf("%s: again = %+v, want empty", device, got)
		}
	}

	// Once one answers, a device that hasn't polled yet doesn't ring.
	if _, err := s.VcallHeartbeat(inv.MeetingID, "bob", Heartbeat{Device: "bob-phone", Name: "iPhone"}); err != nil {
		t.Fatal(err)
	}
	if got := s.PendingInvites("bob", "bob-ipad"); len(got) != 0 {
		t.Fatalf("answered call still rings: %+v", got)
	}
}

func TestMeetingIDsAreDistinct(t *testing.T) {
	if newMeetingID() == newMeetingID() {
		t.Fatal("two meeting IDs collided")
	}
}

func TestPresence(t *testing.T) {
	s := NewStore()
	if s.IsOnline("bob") {
		t.Fatal("unknown user reported online")
	}
	s.PendingInvites("bob", "") // polling counts as presence
	if !s.IsOnline("bob") {
		t.Fatal("polling user not reported online")
	}
}

func TestIdleVcallsAreForgotten(t *testing.T) {
	s := NewStore()
	inv, _ := s.PlaceVcall("bob", "", "", Invite{From: "alice", MeetingID: newMeetingID()})
	s.vcalls[inv.MeetingID].touched = time.Now().Add(-vcallIdleTTL - time.Second)
	if _, err := s.VcallHeartbeat(inv.MeetingID, "alice", Heartbeat{}); err != errNoVcall {
		t.Fatalf("heartbeat on an idle call: %v, want errNoVcall", err)
	}
}

// An app that quit mid-ring never hung up; calling again replaces that
// call, so the callee rings (and answers) only the one the caller is on.
func TestVcallingAgainReplacesTheRingingVcall(t *testing.T) {
	s := NewStore()
	old, _ := s.PlaceVcall("bob", "alice-mac", "Mac", Invite{From: "alice", MeetingID: newMeetingID()})
	carol, _ := s.PlaceVcall("bob", "carol-mac", "Mac", Invite{From: "carol", MeetingID: newMeetingID()})
	answered, _ := s.PlaceVcall("dave", "alice-mac", "Mac", Invite{From: "alice", MeetingID: newMeetingID()})
	if _, err := s.VcallHeartbeat(answered.MeetingID, "dave", Heartbeat{Device: "dave-phone"}); err != nil {
		t.Fatal(err)
	}

	again, _ := s.PlaceVcall("bob", "alice-mac", "Mac", Invite{From: "alice", MeetingID: newMeetingID()})
	s.PlaceVcall("dave", "alice-mac", "Mac", Invite{From: "alice", MeetingID: newMeetingID()})

	got := s.PendingInvites("bob", "bob-phone")
	if len(got) != 2 || got[0].MeetingID != carol.MeetingID || got[1].MeetingID != again.MeetingID {
		t.Fatalf("PendingInvites = %+v, want carol's call and alice's new one", got)
	}
	if st, err := s.VcallStatus(old.MeetingID, "alice", "alice-mac"); err != nil || st.EndedBy != "alice" {
		t.Fatalf("old call: %+v, %v; want ended by alice", st, err)
	}
	// Bob's app that already rang for the old call hears it's over.
	if st, _ := s.VcallStatus(old.MeetingID, "bob", "bob-mac"); st.EndedBy == "" {
		t.Fatal("old call still ringing for bob")
	}
	// An answered call isn't touched by calling that person again.
	if st, _ := s.VcallStatus(answered.MeetingID, "alice", "alice-mac"); st.EndedBy != "" {
		t.Fatalf("answered call ended: %+v", st)
	}
}
