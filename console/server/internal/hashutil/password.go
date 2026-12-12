package hashutil

import (
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/base64"
	"encoding/hex"
	"fmt"
	"strings"

	"golang.org/x/crypto/pbkdf2"
)

const pbkdfRounds = 120000

// Hash 使用 PBKDF2-SHA256，格式 pbkdf2$rounds$salt$hash。
func Hash(pw string) string {
	salt := make([]byte, 16)
	_, _ = rand.Read(salt)
	dk := pbkdf2.Key([]byte(pw), salt, pbkdfRounds, 32, sha256.New)
	return fmt.Sprintf("pbkdf2$%d$%s$%s", pbkdfRounds, hex.EncodeToString(salt), base64.StdEncoding.EncodeToString(dk))
}

func Check(stored, pw string) bool {
	parts := strings.Split(stored, "$")
	if len(parts) != 4 || parts[0] != "pbkdf2" {
		return false
	}
	var rounds int
	_, _ = fmt.Sscanf(parts[1], "%d", &rounds)
	salt, err := hex.DecodeString(parts[2])
	if err != nil {
		return false
	}
	want, err := base64.StdEncoding.DecodeString(parts[3])
	if err != nil {
		return false
	}
	got := pbkdf2.Key([]byte(pw), salt, rounds, len(want), sha256.New)
	return subtle.ConstantTimeCompare(got, want) == 1
}
