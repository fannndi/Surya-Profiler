package com.suryaprofiler.ui

import androidx.lifecycle.viewModelScope
import com.suryaprofiler.core.PrivacyClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Settings: read the privacy system-mod status (root CLI). */
internal fun HomeViewModel.refreshPrivacy() {
    viewModelScope.launch(Dispatchers.IO) {
        runCatching { PrivacyClient.status() }
            .onSuccess { st ->
                _state.update { it.copy(privacy = st, privacyError = null) }
            }
            .onFailure { e ->
                _state.update { it.copy(privacyError = e.message ?: "privacy status failed") }
            }
    }
}

/** Settings: patch the framework into /data + install the boot script. */
internal fun HomeViewModel.installPrivacy() {
    if (_state.value.privacyBusy) return
    _state.update { it.copy(privacyBusy = true, privacyError = null) }
    viewModelScope.launch(Dispatchers.IO) {
        runCatching { PrivacyClient.install() }
            .onSuccess { st ->
                _state.update { it.copy(privacyBusy = false, privacy = st) }
            }
            .onFailure { e ->
                _state.update {
                    it.copy(privacyBusy = false, privacyError = e.message ?: "install failed")
                }
            }
    }
}

/** Settings: remove scripts/patched copies (live mount until reboot). */
internal fun HomeViewModel.removePrivacy() {
    if (_state.value.privacyBusy) return
    _state.update { it.copy(privacyBusy = true, privacyError = null) }
    viewModelScope.launch(Dispatchers.IO) {
        runCatching { PrivacyClient.remove() }
            .onSuccess { st ->
                _state.update { it.copy(privacyBusy = false, privacy = st) }
            }
            .onFailure { e ->
                _state.update {
                    it.copy(privacyBusy = false, privacyError = e.message ?: "remove failed")
                }
            }
    }
}

/** Settings: mount + restart zygote (the app process will restart). */
internal fun HomeViewModel.applyPrivacyNow() {
    viewModelScope.launch(Dispatchers.IO) {
        runCatching { PrivacyClient.applyNow() }.onFailure {
            _state.update { s -> s.copy(privacyError = it.message ?: "apply failed") }
        }
    }
}

/** Settings: unmount + restart zygote (restores stock immediately). */
internal fun HomeViewModel.unapplyPrivacyNow() {
    viewModelScope.launch(Dispatchers.IO) {
        runCatching { PrivacyClient.unapplyNow() }.onFailure {
            _state.update { s -> s.copy(privacyError = it.message ?: "restore failed") }
        }
    }
}

internal fun HomeViewModel.rebootDevice() {
    viewModelScope.launch(Dispatchers.IO) {
        runCatching { PrivacyClient.reboot() }.onFailure {
            _state.update { s -> s.copy(privacyError = it.message ?: "reboot failed") }
        }
    }
}

internal fun HomeViewModel.onHideDevOptions(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) { config.hideDevOptions = v }
}

internal fun HomeViewModel.setDevHideApps(apps: Set<String>) {
    viewModelScope.launch(Dispatchers.IO) { config.setDevHideApps(apps) }
}
