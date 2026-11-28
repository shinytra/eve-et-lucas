package fr.eveetlucas.sharetarget

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.util.Log
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class OpenInAppArgs {
  var url: String? = null
  var packages: List<String>? = null
}

@InvokeArg
class AckSharesArgs {
  var ids: List<String>? = null
}

/** Pont entre le code Rust de l'appli et les partages reçus. */
@TauriPlugin
class ShareTargetPlugin(private val activity: Activity) : Plugin(activity) {

  companion object {
    /** Instance vivante (appli ouverte), pour prévenir le Rust d'un partage. */
    @Volatile
    private var instance: ShareTargetPlugin? = null

    /** Sans effet si l'appli n'est pas ouverte : le partage reste enregistré. */
    fun notifyShare(share: SharedText) {
      val plugin = instance ?: return
      try {
        plugin.trigger("share", share.toJSObject())
      } catch (e: Exception) {
        Log.w(TAG, "Appli non prévenue du partage", e)
      }
    }
  }

  override fun load(webView: WebView) {
    super.load(webView)
    instance = this
  }

  override fun onDestroy(activity: AppCompatActivity) {
    if (instance === this) instance = null
    super.onDestroy(activity)
  }

  @Command
  fun peekShares(invoke: Invoke) {
    val shares = JSArray()
    for (share in ShareStore.peek(activity)) shares.put(share.toJson())
    val result = JSObject()
    result.put("shares", shares)
    invoke.resolve(result)
  }

  /**
   * Ouvre le lien dans la première appli de la liste qui est installée et sait
   * l'ouvrir (par exemple Morphe YouTube Music avant l'appli officielle : une
   * appli modifiée ne peut pas être « l'appli par défaut » des liens
   * music.youtube.com, Android ouvrirait sinon le navigateur).
   */
  @Command
  fun openInApp(invoke: Invoke) {
    val args = invoke.parseArgs(OpenInAppArgs::class.java)
    val url = args.url
    // Seulement des liens YouTube Music (préparés par le cœur Rust).
    if (url == null || !url.startsWith("https://music.youtube.com/")) {
      invoke.reject("Lien refusé.")
      return
    }
    var opened: String? = null
    for (pkg in args.packages.orEmpty()) {
      val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
        .setPackage(pkg)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      try {
        activity.startActivity(intent)
        opened = pkg
        break
      } catch (e: ActivityNotFoundException) {
        // Pas installée (ou ne sait pas ouvrir ce lien) : la suivante.
      } catch (e: SecurityException) {
        Log.w(TAG, "Appli $pkg refusée", e)
      }
    }
    val result = JSObject()
    result.put("opened", opened)
    invoke.resolve(result)
  }

  @Command
  fun ackShares(invoke: Invoke) {
    val args = invoke.parseArgs(AckSharesArgs::class.java)
    ShareStore.ack(activity, args.ids ?: emptyList())
    invoke.resolve()
  }
}
