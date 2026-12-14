package io.github.vovnit.copiera

import android.app.Application
import io.github.vovnit.copiera.core.CopieraEngine
import io.github.vovnit.copiera.core.EngineConfig
import io.github.vovnit.copiera.core.Platform
import io.github.vovnit.copiera.data.EngineEvents
import io.github.vovnit.copiera.data.KeystoreSecretStore
import io.github.vovnit.copiera.sync.SyncWorker

/** Owns the one engine instance for the process. */
class CopieraApp : Application() {
    val events = EngineEvents()

    val engine: CopieraEngine by lazy {
        val dir = filesDir.resolve("copiera").apply { mkdirs() }
        CopieraEngine(EngineConfig(dataDir = dir.absolutePath, platform = Platform.ANDROID), KeystoreSecretStore(this))
            .also { it.setObserver(events) }
    }

    override fun onCreate() {
        super.onCreate()
        SyncWorker.schedule(this)
    }
}
