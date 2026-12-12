package nodeauth

import (
	"bytes"
	"encoding/json"
	"net/http/httptest"
	"path/filepath"
	"testing"

	"github.com/easytier/private-console/server/internal/store"
)

func TestInvalidEnrollmentKeyReturnsEmptyNetworkConfigList(t *testing.T) {
	st, err := store.Open(filepath.Join(t.TempDir(), "console.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.DB.Close()

	server := &Server{Store: st}
	request := httptest.NewRequest("POST", "/validate-token", bytes.NewBufferString(`{"token":"revoked-key","machine_id":"machine"}`))
	response := httptest.NewRecorder()
	server.Handler().ServeHTTP(response, request)

	if response.Code != 200 {
		t.Fatalf("unexpected status: %d", response.Code)
	}
	var result struct {
		Valid                 bool                   `json:"valid"`
		ManagedNetworkConfigs []managedNetworkConfig `json:"managed_network_configs"`
		ConfigRevision        string                 `json:"config_revision"`
	}
	if err := json.Unmarshal(response.Body.Bytes(), &result); err != nil {
		t.Fatal(err)
	}
	if result.Valid {
		t.Fatal("revoked enrollment key should be rejected")
	}
	if result.ManagedNetworkConfigs == nil {
		t.Fatal("managed_network_configs must be an empty array, not null")
	}
	if len(result.ManagedNetworkConfigs) != 0 {
		t.Fatalf("unexpected managed configs: %d", len(result.ManagedNetworkConfigs))
	}
}
