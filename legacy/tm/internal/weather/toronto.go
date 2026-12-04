package weather

import (
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"
	"unicode"
)

const (
	torontoEndpoint = "https://api.weather.gc.ca/collections/citypageweather-realtime/items/on-143?f=json"
	requestTimeout  = 3 * time.Second
	maxResponseSize = 1 << 20
	maxAge          = 3 * time.Hour
	maxClockSkew    = 5 * time.Minute
)

// Toronto returns the latest Toronto weather observation from Environment and
// Climate Change Canada, formatted for the report header.
func Toronto() (string, error) {
	client := &http.Client{Timeout: requestTimeout}
	return currentToronto(client, time.Now())
}

func currentToronto(client *http.Client, now time.Time) (string, error) {
	response, err := client.Get(torontoEndpoint)
	if err != nil {
		return "", fmt.Errorf("request Toronto weather: %w", err)
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK {
		return "", fmt.Errorf("Toronto weather feed returned HTTP %d", response.StatusCode)
	}

	body, err := io.ReadAll(io.LimitReader(response.Body, maxResponseSize+1))
	if err != nil {
		return "", fmt.Errorf("read Toronto weather: %w", err)
	}
	if len(body) > maxResponseSize {
		return "", fmt.Errorf("Toronto weather response exceeds %d bytes", maxResponseSize)
	}

	var feature struct {
		Properties struct {
			Identifier        string `json:"identifier"`
			CurrentConditions struct {
				Condition struct {
					English string `json:"en"`
				} `json:"condition"`
				Temperature struct {
					Units struct {
						English string `json:"en"`
					} `json:"units"`
					Value struct {
						English *float64 `json:"en"`
					} `json:"value"`
				} `json:"temperature"`
				Timestamp struct {
					English time.Time `json:"en"`
				} `json:"timestamp"`
			} `json:"currentConditions"`
		} `json:"properties"`
	}
	if err := json.Unmarshal(body, &feature); err != nil {
		return "", fmt.Errorf("decode Toronto weather: %w", err)
	}

	observation := feature.Properties.CurrentConditions
	condition := strings.TrimSpace(observation.Condition.English)
	temperature := observation.Temperature.Value.English
	if feature.Properties.Identifier != "on-143" || condition == "" ||
		temperature == nil || observation.Temperature.Units.English != "C" {
		return "", fmt.Errorf("Toronto weather feed has no complete current observation")
	}
	if strings.ContainsFunc(condition, func(r rune) bool {
		return unicode.IsControl(r) || r == '\uFFFE' || r == '\uFFFF'
	}) {
		return "", fmt.Errorf("Toronto weather condition contains invalid text")
	}
	age := now.Sub(observation.Timestamp.English)
	if age > maxAge || age < -maxClockSkew {
		return "", fmt.Errorf("Toronto weather observation is outside the current time window")
	}
	return fmt.Sprintf("%s / %g °C", condition, *temperature), nil
}
