(function () {
  'use strict';

  if (window.CatalogAnalytics) return;

  var STORAGE_KEY = 'catalog_analytics_consent';
  var MAX_PENDING_EVENTS = 20;
  var gtagInitialized = false;
  var fetchedConfig = null;
  var configFetchPromise = null;
  var pendingEvents = [];

  function getSyncConfig() {
    if (window.__CATALOG_CONFIG__) {
      return window.__CATALOG_CONFIG__;
    }
    var elem = document.getElementById('catalog-config');
    if (elem && elem.textContent) {
      try {
        return JSON.parse(elem.textContent);
      } catch (e) {
        console.warn('Failed to parse catalog-config JSON', e);
      }
    }
    return null;
  }

  function getConfig() {
    return (
      getSyncConfig() ||
      fetchedConfig || {
        environment: 'development',
        analytics: {
          enabled: false,
          measurement_id: null,
          production_host: 'ride.v79tx.com',
        },
      }
    );
  }

  function getConsent() {
    try {
      var val = localStorage.getItem(STORAGE_KEY);
      if (val === 'allowed') return 'allowed';
      if (val === 'declined') return 'declined';
    } catch (_) {}
    return 'unset';
  }

  function checkGates() {
    var config = getConfig();
    var env = config.environment || 'development';
    var analytics = config.analytics || {};
    var enabled = !!analytics.enabled;
    var measurementId = analytics.measurement_id;
    var productionHost = analytics.production_host;
    var consent = getConsent();
    var currentHost = window.location.hostname;

    // Gate 1: Build environment == "production"
    if (env !== 'production') {
      return { allowed: false, reason: 'env_not_production' };
    }
    // Gate 2: Runtime window.location.hostname == production_host
    if (!productionHost || currentHost !== productionHost) {
      return { allowed: false, reason: 'hostname_mismatch' };
    }
    // Gate 3: analytics.enabled == true && measurement_id is present
    if (!enabled || !measurementId) {
      return { allowed: false, reason: 'analytics_not_enabled' };
    }
    // Gate 4: Opt-out model — allowed unless visitor explicitly declined
    if (consent === 'declined') {
      return { allowed: false, reason: 'consent_declined' };
    }

    return { allowed: true, measurementId: measurementId };
  }

  function sanitizeEvent(name, params) {
    var p = params || {};
    if (name === 'catalog_object_open') {
      return {
        object_kind: String(p.object_kind || ''),
        object_id: String(p.object_id || ''),
      };
    }
    if (name === 'catalog_filter_apply') {
      return {
        category: String(p.category || ''),
      };
    }
    if (name === 'catalog_search_empty') {
      return {
        result_count: 0,
      };
    }
    if (name === 'catalog_maps_click') {
      return {
        object_kind: String(p.object_kind || ''),
        object_id: String(p.object_id || ''),
      };
    }
    if (name === 'catalog_gpx_download') {
      return {
        object_kind: 'route',
        object_id: String(p.object_id || ''),
      };
    }
    if (name === 'catalog_share') {
      return {
        object_kind: String(p.object_kind || ''),
        object_id: String(p.object_id || ''),
      };
    }
    if (name === 'catalog_open_map_click') {
      return {
        object_kind: String(p.object_kind || ''),
        object_id: String(p.object_id || ''),
      };
    }
    return null;
  }

  function checkAndInitGtag() {
    var gateResult = checkGates();
    if (!gateResult.allowed) {
      return false;
    }

    if (gtagInitialized) {
      return true;
    }

    var measurementId = gateResult.measurementId;

    if (typeof window.gtag !== 'function') {
      window.dataLayer = window.dataLayer || [];
      window.gtag = function () {
        window.dataLayer.push(arguments);
      };

      if (!window.__CATALOG_DISABLE_SCRIPT_INJECTION__) {
        var script = document.createElement('script');
        script.async = true;
        script.src = 'https://www.googletagmanager.com/gtag/js?id=' + encodeURIComponent(measurementId);
        document.head.appendChild(script);
      }
    }

    try {
      window.gtag('js', new Date());
      window.gtag('config', measurementId, {
        send_page_view: true,
        allow_google_signals: false,
        restricted_data_processing: true,
      });
      gtagInitialized = true;
    } catch (e) {
      console.warn('Error configuring gtag', e);
    }

    return true;
  }

  function flushPendingEvents() {
    if (pendingEvents.length === 0) return;
    var queue = pendingEvents;
    pendingEvents = [];
    if (!checkAndInitGtag()) {
      return;
    }
    for (var i = 0; i < queue.length; i++) {
      var item = queue[i];
      try {
        if (typeof window.gtag === 'function') {
          window.gtag('event', item.name, item.params);
        }
      } catch (e) {
        console.warn('Error tracking queued event', e);
      }
    }
  }

  function loadRemoteConfig() {
    if (getSyncConfig() || fetchedConfig || getConsent() === 'declined') {
      return false;
    }
    if (configFetchPromise) {
      return false;
    }
    if (typeof window.fetch !== 'function') {
      return false;
    }
    configFetchPromise = window
      .fetch('/data/site-config.json', { credentials: 'same-origin' })
      .then(function (res) {
        if (!res || !res.ok) return null;
        return res.json();
      })
      .then(function (data) {
        if (data && typeof data === 'object') {
          fetchedConfig = data;
          if (getConsent() !== 'declined') {
            checkAndInitGtag();
            flushPendingEvents();
          } else {
            pendingEvents = [];
          }
        }
      })
      .catch(function () {
        // Silently ignore fetch errors on static pages
      });
    return false;
  }

  function initOrLoadConfig() {
    if (getSyncConfig() || fetchedConfig) {
      return checkAndInitGtag();
    }
    return loadRemoteConfig();
  }

  function setConsent(status) {
    try {
      if (status === 'allowed') {
        localStorage.setItem(STORAGE_KEY, 'allowed');
      } else if (status === 'declined') {
        localStorage.setItem(STORAGE_KEY, 'declined');
      } else {
        localStorage.removeItem(STORAGE_KEY);
      }
    } catch (_) {}

    if (status === 'declined') {
      pendingEvents = [];
      if (typeof window.gtag === 'function') {
        try {
          window.gtag('consent', 'update', {
            analytics_storage: 'denied',
          });
        } catch (_) {}
      }
    } else if (gtagInitialized && typeof window.gtag === 'function') {
      try {
        window.gtag('consent', 'update', {
          analytics_storage: 'granted',
        });
      } catch (_) {}
    } else {
      initOrLoadConfig();
    }
  }

  function trackEvent(name, params) {
    if (getConsent() === 'declined') {
      return;
    }

    var cleanParams = sanitizeEvent(name, params);
    if (!cleanParams) {
      console.warn('Unknown catalog analytics event:', name);
      return;
    }

    if (!getSyncConfig() && !fetchedConfig) {
      if (pendingEvents.length < MAX_PENDING_EVENTS) {
        pendingEvents.push({ name: name, params: cleanParams });
      }
      loadRemoteConfig();
      return;
    }

    var gateResult = checkGates();
    if (!gateResult.allowed) {
      return;
    }

    if (!gtagInitialized) {
      if (!checkAndInitGtag()) {
        return;
      }
    }

    try {
      if (typeof window.gtag === 'function') {
        window.gtag('event', name, cleanParams);
      }
    } catch (e) {
      console.warn('Error tracking event', e);
    }
  }

  function handleDelegatedClick(e) {
    var target = e && e.target && e.target.closest ? e.target.closest('[data-analytics-event]') : null;
    if (!target) return;
    var eventName = target.getAttribute('data-analytics-event');
    if (!eventName) return;
    var params = {};
    var kind = target.getAttribute('data-analytics-kind');
    var id = target.getAttribute('data-analytics-id');
    var category = target.getAttribute('data-analytics-category');
    if (kind !== null) params.object_kind = kind;
    if (id !== null) params.object_id = id;
    if (category !== null) params.category = category;
    trackEvent(eventName, params);
  }

  document.addEventListener('click', handleDelegatedClick);

  window.CatalogAnalytics = {
    init: initOrLoadConfig,
    getConsent: getConsent,
    setConsent: setConsent,
    trackEvent: trackEvent,
    isAnalyticsActive: function () {
      return checkGates().allowed;
    },
  };

  // Default-on (opt-out): initialize on load unless visitor explicitly declined
  if (getConsent() !== 'declined') {
    initOrLoadConfig();
  }
})();
