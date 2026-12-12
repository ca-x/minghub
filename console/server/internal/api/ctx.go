package api

import (
	"context"

	"github.com/easytier/private-console/server/internal/store"
)

type valueKey struct{ k ctxKey }

func withVal(ctx context.Context, k ctxKey, v any) context.Context {
	return context.WithValue(ctx, valueKey{k}, v)
}

func userFrom(r interface{ Context() context.Context }) *store.User {
	if u, ok := r.Context().Value(valueKey{ctxUser}).(*store.User); ok {
		return u
	}
	return nil
}

func memberFrom(r interface{ Context() context.Context }) *store.Member {
	if m, ok := r.Context().Value(valueKey{ctxMember}).(*store.Member); ok {
		return m
	}
	return nil
}

func (a *API) tenantFrom(r interface {
	Context() context.Context
	PathValue(string) string
}) *store.Tenant {
	tid, _ := r.Context().Value(valueKey{ctxTenant}).(string)
	t, _ := a.Store.GetTenant(tid)
	return t
}
