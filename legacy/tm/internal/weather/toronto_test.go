package weather

import (
	"errors"
	"io"
	"net/http"
	"strings"
	"testing"
	"time"
)

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(request *http.Request) (*http.Response, error) {
	return f(request)
}

func TestCurrentToronto(t *testing.T) {
	now := time.Date(2026, time.January, 1, 15, 30, 0, 0, time.UTC)
	// Synthetic observation in the format of the GeoMet Toronto item.
	const observation = `{"type":"Feature","properties":{"identifier":"on-143","currentConditions":{"timestamp":{"en":"2026-01-01T15:00:00Z"},"condition":{"en":"Light Snow"},"temperature":{"units":{"en":"C"},"value":{"en":-1.2}}},"forecastGroup":{"temperature":{"value":{"en":4}}}}}`

	tests := []struct {
		name   string
		body   string
		status int
		want   string
	}{
		{name: "negative temperature", body: observation, status: http.StatusOK, want: "Light Snow / -1.2 °C"},
		{name: "zero temperature", body: strings.Replace(observation, "-1.2", "0", 1), status: http.StatusOK, want: "Light Snow / 0 °C"},
		{name: "missing temperature", body: strings.Replace(observation, "-1.2", "null", 1), status: http.StatusOK},
		{name: "missing condition", body: strings.Replace(observation, "Light Snow", " ", 1), status: http.StatusOK},
		{name: "invalid condition", body: strings.Replace(observation, "Light Snow", `Snow\u0000Fall`, 1), status: http.StatusOK},
		{name: "wrong units", body: strings.Replace(observation, `"C"`, `"F"`, 1), status: http.StatusOK},
		{name: "wrong site", body: strings.Replace(observation, "on-143", "on-24", 1), status: http.StatusOK},
		{name: "stale observation", body: strings.Replace(observation, "15:00:00", "12:29:00", 1), status: http.StatusOK},
		{name: "future observation", body: strings.Replace(observation, "15:00:00", "15:36:00", 1), status: http.StatusOK},
		{name: "malformed JSON", body: observation + "trailing data", status: http.StatusOK},
		{name: "excessive response", body: observation + strings.Repeat(" ", maxResponseSize), status: http.StatusOK},
		{name: "HTTP failure", body: observation, status: http.StatusServiceUnavailable},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			client := &http.Client{
				Transport: roundTripFunc(func(request *http.Request) (*http.Response, error) {
					if request.Method != http.MethodGet || request.URL.String() != torontoEndpoint {
						t.Fatalf("unexpected weather request %s %s", request.Method, request.URL)
					}
					return &http.Response{
						StatusCode: tc.status,
						Body:       io.NopCloser(strings.NewReader(tc.body)),
					}, nil
				}),
			}

			got, err := currentToronto(client, now)
			if got != tc.want || (err != nil) != (tc.want == "") {
				t.Fatalf("currentToronto() = %q, %v; want %q", got, err, tc.want)
			}
		})
	}
}

func TestCurrentTorontoPropagatesConnectionError(t *testing.T) {
	connectionError := errors.New("connection unavailable")
	client := &http.Client{
		Transport: roundTripFunc(func(*http.Request) (*http.Response, error) {
			return nil, connectionError
		}),
	}
	if got, err := currentToronto(client, time.Now()); got != "" || !errors.Is(err, connectionError) {
		t.Fatalf("currentToronto() = %q, %v; want connection error", got, err)
	}
}
