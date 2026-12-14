package io.github.vovnit.copiera.sync

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import io.github.vovnit.copiera.CopieraApp
import io.github.vovnit.copiera.core.CopieraException
import io.github.vovnit.copiera.core.SyncProvider
import java.util.concurrent.TimeUnit

/** Background maintenance (retention, auto-lock) and sync, batched by WorkManager. */
class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val engine = (applicationContext as CopieraApp).engine
        try {
            engine.runMaintenance()
        } catch (_: CopieraException) {
            // sync can still run; maintenance retries next time
        }
        if (engine.settings().sync.provider == SyncProvider.NONE) return Result.success()
        return try {
            engine.syncNow()
            Result.success()
        } catch (_: CopieraException.SyncPassphraseRequired) {
            Result.success() // the app asks for it next time it opens
        } catch (_: CopieraException.Network) {
            Result.retry()
        } catch (_: CopieraException) {
            Result.failure()
        }
    }

    companion object {
        private const val NAME = "copiera.sync"

        fun schedule(context: Context) {
            val request = PeriodicWorkRequestBuilder<SyncWorker>(30, TimeUnit.MINUTES)
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork(NAME, ExistingPeriodicWorkPolicy.UPDATE, request)
        }
    }
}
