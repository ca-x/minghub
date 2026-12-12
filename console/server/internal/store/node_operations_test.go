package store

import (
	"database/sql"
	"testing"
)

func TestNodeOperationWaitsAndCompletes(t *testing.T) {
	db, err := sql.Open("sqlite", ":memory:")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	if _, err := db.Exec(`CREATE TABLE node_operations (
		id TEXT PRIMARY KEY, tenant_id TEXT NOT NULL, node_id TEXT NOT NULL UNIQUE, status TEXT NOT NULL,
		phase TEXT NOT NULL, wait_reason TEXT, next_attempt_at TEXT, last_error TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
	)`); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(`CREATE TABLE nodes (id TEXT PRIMARY KEY, device_id TEXT NOT NULL)`); err != nil {
		t.Fatal(err)
	}
	store := &Store{DB: db}

	operation, err := store.StartNodeAttachOperation("tenant", "node", false)
	if err != nil {
		t.Fatal(err)
	}
	if operation == nil || operation.Status != "waiting" || operation.Phase != "attach" || operation.WaitReason == nil || *operation.WaitReason != "device_offline" {
		t.Fatalf("unexpected waiting operation: %#v", operation)
	}
	if _, err := db.Exec(`INSERT INTO nodes(id,device_id) VALUES('node','device')`); err != nil {
		t.Fatal(err)
	}
	if err := store.CompleteNodeOperationsByDevice("device"); err != nil {
		t.Fatal(err)
	}
	current, err := store.GetCurrentNodeOperation("tenant", "node")
	if err != nil {
		t.Fatal(err)
	}
	if current != nil {
		t.Fatalf("completed operation should not be current: %#v", current)
	}
}
