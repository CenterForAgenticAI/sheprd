package org.sheprd.remote

import android.app.Application
import kotlinx.coroutines.MainScope
import org.sheprd.remote.data.AppRepository
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.deploy.ServerDeployController
import org.sheprd.remote.system.SheprdNotifications
import org.sheprd.remote.vault.AndroidVaultKeys
import org.sheprd.remote.vault.VaultController
import org.sheprd.remote.vault.VaultFileStore

/**
 * Application entry point owning the singleton [AppRepository] and [FleetController]
 * so Activities, Glance widgets, Quick Settings tiles, Share targets, and notification
 * receivers share one live connection pool and cached state.
 */
class SheprdApp : Application() {
    lateinit var repository: AppRepository
        private set
    lateinit var fleet: FleetController
        private set
    lateinit var serverDeploy: ServerDeployController
        private set

    /** The secret vault; built on first use, since most launches never open it. */
    val vault: VaultController by lazy {
        VaultController(AndroidVaultKeys(this), VaultFileStore(this), MainScope())
    }

    override fun onCreate() {
        super.onCreate()
        SheprdNotifications.createChannels(this)
        repository = AppRepository(this)
        fleet = FleetController(this, repository)
        serverDeploy = ServerDeployController(this, fleet)
    }

    companion object {
        fun from(context: android.content.Context): SheprdApp =
            context.applicationContext as SheprdApp
    }
}
