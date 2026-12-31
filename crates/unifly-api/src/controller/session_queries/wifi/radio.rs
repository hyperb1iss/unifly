use serde_json::{Map, Value, json};

use super::super::common::{redact_sensitive_value, unverified_write, valid_id};
use crate::controller::support::require_session;
use crate::{Controller, CoreError, MacAddress, SessionClient};

fn invalid(reason: &str) -> CoreError {
    CoreError::ValidationFailed {
        message: format!("invalid radio settings: {reason}"),
    }
}

async fn device_radios(
    session: &SessionClient,
    mac: &MacAddress,
) -> Result<(String, Vec<Value>), CoreError> {
    let mut device =
        session
            .get_device_raw(mac.as_str())
            .await?
            .ok_or_else(|| CoreError::DeviceNotFound {
                identifier: mac.to_string(),
            })?;
    let id = device["_id"]
        .as_str()
        .filter(|id| valid_id(id))
        .ok_or_else(|| invalid("missing or invalid device ID"))?
        .to_owned();
    let rows = device["radio_table"]
        .as_array_mut()
        .filter(|rows| !rows.is_empty() && rows.iter().all(|row| row["radio"].is_string()))
        .ok_or_else(|| invalid("device has no readable radio table"))?;
    Ok((id, std::mem::take(rows)))
}

fn selected(rows: &[Value], band: &str) -> Result<usize, CoreError> {
    let radio = match band {
        "2.4" => "ng",
        "5" => "na",
        "6" => "6e",
        _ => return Err(invalid("band must be 2.4, 5 or 6 GHz")),
    };
    let mut matches = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row["radio"] == radio);
    let (index, _) = matches
        .next()
        .ok_or_else(|| invalid(&format!("no {band} GHz radio on this device")))?;
    if matches.next().is_some() {
        return Err(invalid(&format!(
            "multiple {band} GHz radios on this device"
        )));
    }
    Ok(index)
}

// Controllers vary between numbers and numeric strings for radio fields.
fn token(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(String::from)
        .or_else(|| value.as_number().map(ToString::to_string))
}

fn integer(value: &Value) -> Option<i64> {
    token(value)?.parse().ok()
}

fn changes(row: &Value, fields: &Map<String, Value>) -> Result<Map<String, Value>, CoreError> {
    let mut patch = Map::new();
    for (key, value) in fields {
        match key.as_str() {
            "channel" => {
                let channel = match integer(value) {
                    Some(n @ 1..=233) => n.to_string(),
                    _ if value == "auto" => "auto".to_owned(),
                    _ => return Err(invalid("channel must be auto or a positive channel number")),
                };
                patch.insert("channel".into(), Value::String(channel));
            }
            "width" => {
                let width = integer(value)
                    .filter(|n| matches!(n, 20 | 40 | 80 | 160 | 320))
                    .ok_or_else(|| invalid("width must be 20, 40, 80, 160 or 320 MHz"))?;
                if (row["radio"] == "ng" && width > 40) || (row["radio"] == "na" && width > 160) {
                    return Err(invalid("channel width exceeds the selected band's maximum"));
                }
                patch.insert("ht".into(), Value::String(width.to_string()));
            }
            "power" => {
                let mode = if let Some(dbm) = integer(value) {
                    if dbm < integer(&row["min_txpower"]).unwrap_or(0)
                        || dbm > integer(&row["max_txpower"]).unwrap_or(100)
                    {
                        return Err(invalid("power is outside this radio's dBm range"));
                    }
                    patch.insert("tx_power".into(), Value::from(dbm));
                    "custom"
                } else {
                    value
                        .as_str()
                        .filter(|s| matches!(*s, "auto" | "low" | "medium" | "high"))
                        .ok_or_else(|| {
                            invalid("power must be auto, low, medium, high or a dBm value")
                        })?
                };
                patch.insert("tx_power_mode".into(), Value::from(mode));
            }
            "band" => (),
            _ => return Err(invalid(&format!("unknown field {key}"))),
        }
    }
    if patch.is_empty() {
        return Err(invalid("supply channel, width or power"));
    }
    Ok(patch)
}

impl Controller {
    /// Configured radio settings, including automatic channels and power modes.
    pub async fn get_device_radios(
        &self,
        mac: &MacAddress,
        band: Option<&str>,
    ) -> Result<Vec<Value>, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        let (_, rows) = device_radios(session, mac).await?;
        if let Some(band) = band {
            return Ok(vec![redact_sensitive_value(&rows[selected(&rows, band)?])]);
        }
        Ok(rows.iter().map(redact_sensitive_value).collect())
    }

    /// Update one band, preserving every other radio and all unrelated settings.
    pub async fn set_device_radio(
        &self,
        mac: &MacAddress,
        body: &Value,
    ) -> Result<Value, CoreError> {
        let fields = body
            .as_object()
            .ok_or_else(|| invalid("expected an object"))?;
        let band = token(&body["band"]).ok_or_else(|| invalid("supply a band"))?;
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        // Like port overrides, radio_table is a whole-device read/modify/write.
        let _guard = self.inner.port_writes.acquire(mac).await;
        let (id, mut rows) = device_radios(session, mac).await?;
        let index = selected(&rows, &band)?;
        let patch = changes(&rows[index], fields)?;
        let row = rows[index]
            .as_object_mut()
            .ok_or_else(|| invalid("expected a radio record"))?;
        if patch.contains_key("tx_power_mode") {
            row.remove("tx_power");
        }
        row.extend(patch.clone());
        session
            .put::<Value>(
                session.site_url(&format!("rest/device/{id}")),
                &json!({"radio_table":rows}),
            )
            .await?;
        let unverified = |_| unverified_write(&format!("devices radio get {mac}"));
        let (saved_id, saved) = device_radios(session, mac).await.map_err(unverified)?;
        let radio = &saved[selected(&saved, &band).map_err(unverified)?];
        if id != saved_id
            || patch
                .iter()
                .any(|(key, wanted)| token(&radio[key]) != token(wanted))
        {
            return Err(CoreError::OperationFailed {
                message: format!(
                    "controller accepted the change but did not confirm the {band} GHz settings"
                ),
            });
        }
        Ok(redact_sensitive_value(radio))
    }
}
