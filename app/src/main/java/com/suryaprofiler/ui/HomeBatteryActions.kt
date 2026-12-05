package com.suryaprofiler.ui

import androidx.lifecycle.viewModelScope
import com.suryaprofiler.dynamic.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Read-only battery temperature warning. */
internal fun HomeViewModel.onTempWarn(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) {
        config.tempWarn = v
        _state.update { it.copy(tempWarn = config.tempWarn) }
    }
}

internal fun HomeViewModel.onTempWarnC(v: Float) {
    viewModelScope.launch(Dispatchers.IO) {
        val ok = config.setTempWarnC(v)
        _state.update { it.copy(tempWarnC = if (ok) v else config.tempWarnC) }
    }
}

/** Screen-off drain report + high-drain notification. */
internal fun HomeViewModel.onDrainAlert(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) {
        config.drainAlert = v
        _state.update { it.copy(drainAlert = config.drainAlert) }
    }
}

internal fun HomeViewModel.onDrainAlertRate(v: Float) {
    viewModelScope.launch(Dispatchers.IO) {
        val ok = config.setDrainAlertRate(v)
        _state.update { it.copy(drainAlertRate = if (ok) v else config.drainAlertRate) }
    }
}

/** Optional system animation-scale hold. */
internal fun HomeViewModel.onAnimationScale(v: String) {
    viewModelScope.launch(Dispatchers.IO) {
        config.animationScale = v
        _state.update { it.copy(animationScale = config.animationScale) }
    }
}

/** Opt-in background-app hibernation after screen-off. */
internal fun HomeViewModel.onHibernateApps(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) {
        config.hibernateApps = v
        _state.update { it.copy(hibernateApps = config.hibernateApps) }
    }
}

internal fun HomeViewModel.onHibernateMin(v: Int) {
    viewModelScope.launch(Dispatchers.IO) {
        config.hibernateMin = v
        _state.update { it.copy(hibernateMin = config.hibernateMin) }
    }
}

internal fun HomeViewModel.onHibernateMode(v: String) {
    viewModelScope.launch(Dispatchers.IO) {
        config.hibernateMode = v
        _state.update { it.copy(hibernateMode = config.hibernateMode) }
    }
}

internal fun HomeViewModel.setHibernatePkgs(v: Set<String>) {
    viewModelScope.launch(Dispatchers.IO) {
        val ok = config.setHibernatePkgs(v)
        _state.update { it.copy(hibernatePkgs = if (ok) v else config.hibernatePkgs) }
    }
}

internal fun HomeViewModel.setProtectedApps(v: Set<String>) {
    viewModelScope.launch(Dispatchers.IO) {
        val ok = config.setProtectedApps(v)
        _state.update { it.copy(protectedApps = if (ok) v else config.protectedApps) }
    }
}

/** Keep Wi-Fi on while the screen is off. */
internal fun HomeViewModel.onWifiKeep(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) {
        config.wifiKeep = v
        _state.update { it.copy(wifiKeep = config.wifiKeep) }
    }
}
