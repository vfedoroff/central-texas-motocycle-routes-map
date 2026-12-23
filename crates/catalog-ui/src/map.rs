#[cfg(target_arch = "wasm32")]
use catalog_model::ObjectKey;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = Object)]
    pub type JsMapAdapter;

    #[wasm_bindgen(js_name = createMap)]
    pub fn create_map_js(element_id: &str, config: &JsValue) -> JsMapAdapter;

    #[wasm_bindgen(method, js_name = setOverview)]
    pub fn set_overview_js(this: &JsMapAdapter, key: &JsValue, feature: &JsValue);

    #[wasm_bindgen(method, js_name = removeOverview)]
    pub fn remove_overview_js(this: &JsMapAdapter, key: &JsValue);

    #[wasm_bindgen(method, js_name = setPlaces)]
    pub fn set_places_js(this: &JsMapAdapter, points: &JsValue);

    #[wasm_bindgen(method, js_name = setConditions)]
    pub fn set_conditions_js(
        this: &JsMapAdapter,
        visible: bool,
        filter: &str,
        force: bool,
        should_fetch: bool,
    );

    #[wasm_bindgen(method, js_name = setRoutesVisible)]
    pub fn set_routes_visible_js(this: &JsMapAdapter, visible: bool);

    #[wasm_bindgen(method, js_name = setHillCountry)]
    pub fn set_hill_country_js(this: &JsMapAdapter, visible: bool);

    #[wasm_bindgen(method, js_name = setFuelLayer)]
    pub fn set_fuel_layer_js(this: &JsMapAdapter, visible: bool);

    #[wasm_bindgen(method, js_name = setDeadZonesLayer)]
    pub fn set_dead_zones_layer_js(this: &JsMapAdapter, visible: bool);

    #[wasm_bindgen(method, js_name = setRepairLayer)]
    pub fn set_repair_layer_js(this: &JsMapAdapter, visible: bool);

    #[wasm_bindgen(method, js_name = setRouteIndex)]
    pub fn set_route_index_js(this: &JsMapAdapter, routes: &JsValue);

    #[wasm_bindgen(method, js_name = focusCondition)]
    pub fn focus_condition_js(this: &JsMapAdapter, lat: f64, lon: f64, id: &JsValue);

    #[wasm_bindgen(method, js_name = focusFuel)]
    pub fn focus_fuel_js(this: &JsMapAdapter, lat: f64, lon: f64);

    #[wasm_bindgen(method, js_name = focusRepair)]
    pub fn focus_repair_js(this: &JsMapAdapter, lat: f64, lon: f64);

    #[wasm_bindgen(method, js_name = setLegendText)]
    pub fn set_legend_text_js(this: &JsMapAdapter, text: &str);

    #[wasm_bindgen(method, js_name = setSelection)]
    pub fn set_selection_js(this: &JsMapAdapter, key: &JsValue, feature: &JsValue);

    #[wasm_bindgen(method, js_name = clearSelection)]
    pub fn clear_selection_js(this: &JsMapAdapter);

    #[wasm_bindgen(method, js_name = fitBounds)]
    pub fn fit_bounds_js(this: &JsMapAdapter, bounds: &JsValue);

    #[wasm_bindgen(method, js_name = reframeSelection)]
    pub fn reframe_selection_js(this: &JsMapAdapter);

    #[wasm_bindgen(method, js_name = reframeOverview)]
    pub fn reframe_overview_js(this: &JsMapAdapter);

    #[wasm_bindgen(method, js_name = reframeForPanelSnap)]
    pub fn reframe_for_panel_snap_js(this: &JsMapAdapter);

    #[wasm_bindgen(method, js_name = locateUser)]
    pub fn locate_user_js(this: &JsMapAdapter, on_success: &JsValue, on_error: &JsValue);

    #[wasm_bindgen(method, js_name = probeGrantedLocation)]
    pub fn probe_granted_location_js(this: &JsMapAdapter);

    #[wasm_bindgen(method, js_name = locateUserForAlerts)]
    pub fn locate_user_for_alerts_js(this: &JsMapAdapter);

    #[wasm_bindgen(method, js_name = setUserLocation)]
    pub fn set_user_location_js(this: &JsMapAdapter, lat: f64, lon: f64, accuracy: f64);

    #[wasm_bindgen(method, js_name = clearUserLocation)]
    pub fn clear_user_location_js(this: &JsMapAdapter);

    #[wasm_bindgen(method, js_name = resize)]
    pub fn resize_js(this: &JsMapAdapter);

    #[wasm_bindgen(method, js_name = destroy)]
    pub fn destroy_js(this: &JsMapAdapter);
}

#[cfg(target_arch = "wasm32")]
pub struct LeafletMap {
    adapter: Option<JsMapAdapter>,
}

#[cfg(target_arch = "wasm32")]
impl LeafletMap {
    pub fn new(element_id: &str, config: &JsValue) -> Result<Self, JsValue> {
        let adapter = create_map_js(element_id, config);
        Ok(Self {
            adapter: Some(adapter),
        })
    }

    pub fn set_overview(&self, key: &ObjectKey, feature: &JsValue) {
        if let Some(ref adapter) = self.adapter {
            if let Ok(json_str) = serde_json::to_string(key) {
                if let Ok(js_key) = js_sys::JSON::parse(&json_str) {
                    adapter.set_overview_js(&js_key, feature);
                }
            }
        }
    }

    pub fn remove_overview(&self, key: &ObjectKey) {
        if let Some(ref adapter) = self.adapter {
            if let Ok(json_str) = serde_json::to_string(key) {
                if let Ok(js_key) = js_sys::JSON::parse(&json_str) {
                    adapter.remove_overview_js(&js_key);
                }
            }
        }
    }

    pub fn set_places(&self, points: &JsValue) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_places_js(points);
        }
    }

    pub fn set_conditions(&self, visible: bool, filter: &str, force: bool, should_fetch: bool) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_conditions_js(visible, filter, force, should_fetch);
        }
    }

    pub fn set_routes_visible(&self, visible: bool) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_routes_visible_js(visible);
        }
    }

    pub fn set_hill_country(&self, visible: bool) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_hill_country_js(visible);
        }
    }

    pub fn set_fuel_layer(&self, visible: bool) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_fuel_layer_js(visible);
        }
    }

    pub fn set_dead_zones_layer(&self, visible: bool) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_dead_zones_layer_js(visible);
        }
    }

    pub fn set_repair_layer(&self, visible: bool) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_repair_layer_js(visible);
        }
    }

    pub fn set_route_index(&self, routes: &JsValue) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_route_index_js(routes);
        }
    }

    pub fn focus_condition(&self, lat: f64, lon: f64, id: Option<&str>) {
        if let Some(ref adapter) = self.adapter {
            let js_id = match id {
                Some(s) if !s.trim().is_empty() => JsValue::from_str(s),
                _ => JsValue::NULL,
            };
            adapter.focus_condition_js(lat, lon, &js_id);
        }
    }

    pub fn focus_fuel(&self, lat: f64, lon: f64) {
        if let Some(ref adapter) = self.adapter {
            adapter.focus_fuel_js(lat, lon);
        }
    }

    pub fn focus_repair(&self, lat: f64, lon: f64) {
        if let Some(ref adapter) = self.adapter {
            adapter.focus_repair_js(lat, lon);
        }
    }

    pub fn set_legend_text(&self, text: &str) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_legend_text_js(text);
        }
    }

    pub fn set_selection(&self, key: &ObjectKey, feature: &JsValue) {
        if let Some(ref adapter) = self.adapter {
            if let Ok(json_str) = serde_json::to_string(key) {
                if let Ok(js_key) = js_sys::JSON::parse(&json_str) {
                    adapter.set_selection_js(&js_key, feature);
                }
            }
        }
    }

    pub fn clear_selection(&self) {
        if let Some(ref adapter) = self.adapter {
            adapter.clear_selection_js();
        }
    }

    pub fn fit_bounds(&self, bounds: [[f64; 2]; 2]) {
        if let Some(ref adapter) = self.adapter {
            if let Ok(json_str) = serde_json::to_string(&bounds) {
                if let Ok(js_bounds) = js_sys::JSON::parse(&json_str) {
                    adapter.fit_bounds_js(&js_bounds);
                }
            }
        }
    }

    pub fn reframe_selection(&self) {
        if let Some(ref adapter) = self.adapter {
            adapter.reframe_selection_js();
        }
    }

    pub fn reframe_overview(&self) {
        if let Some(ref adapter) = self.adapter {
            adapter.reframe_overview_js();
        }
    }

    pub fn reframe_for_panel_snap(&self) {
        if let Some(ref adapter) = self.adapter {
            adapter.reframe_for_panel_snap_js();
        }
    }

    pub fn locate_user(&self, on_success: &JsValue, on_error: &JsValue) {
        if let Some(ref adapter) = self.adapter {
            adapter.locate_user_js(on_success, on_error);
        }
    }

    pub fn probe_granted_location(&self) {
        if let Some(ref adapter) = self.adapter {
            adapter.probe_granted_location_js();
        }
    }

    pub fn locate_user_for_alerts(&self) {
        if let Some(ref adapter) = self.adapter {
            adapter.locate_user_for_alerts_js();
        }
    }

    pub fn set_user_location(&self, lat: f64, lon: f64, accuracy: f64) {
        if let Some(ref adapter) = self.adapter {
            adapter.set_user_location_js(lat, lon, accuracy);
        }
    }

    pub fn clear_user_location(&self) {
        if let Some(ref adapter) = self.adapter {
            adapter.clear_user_location_js();
        }
    }

    pub fn resize(&self) {
        if let Some(ref adapter) = self.adapter {
            adapter.resize_js();
        }
    }

    pub fn destroy(&mut self) {
        if let Some(adapter) = self.adapter.take() {
            adapter.destroy_js();
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for LeafletMap {
    fn drop(&mut self) {
        self.destroy();
    }
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for LeafletMap {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for LeafletMap {}

#[cfg(not(target_arch = "wasm32"))]
pub struct LeafletMap;

#[cfg(not(target_arch = "wasm32"))]
impl LeafletMap {
    pub fn dummy() -> Self {
        Self
    }
}
