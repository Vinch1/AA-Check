package com.aacheck.app.core

import com.google.gson.Gson
import com.google.gson.JsonArray
import com.google.gson.JsonObject
import rustanything.AppNative

object RustBridge {
    private val gson = Gson()

    fun absoluteUrl(pathOrUrl: String?): String? =
        try {
            val out = callClient("server.absoluteUrl") { scenario ->
                scenario.addProperty("baseUrl", ServerConfig.baseUrl)
                if (pathOrUrl != null) scenario.addProperty("pathOrUrl", pathOrUrl)
            }
            val result = out.get("result")
            if (result == null || result.isJsonNull) null else result.asString
        } catch (_: UnsatisfiedLinkError) {
            absoluteUrlKotlin(pathOrUrl)
        }

    fun wsUrl(): String =
        try {
            val out = callClient("server.wsUrl") { scenario ->
                scenario.addProperty("baseUrl", ServerConfig.baseUrl)
            }
            out.get("result").asString
        } catch (_: UnsatisfiedLinkError) {
            wsUrlKotlin()
        }

    internal fun absoluteUrlKotlin(pathOrUrl: String?): String? {
        if (pathOrUrl.isNullOrBlank()) return null
        return if (pathOrUrl.startsWith("http")) pathOrUrl
        else ServerConfig.baseUrl.trimEnd('/') + "/" + pathOrUrl.trimStart('/')
    }

    internal fun wsUrlKotlin(): String =
        ServerConfig.baseUrl.replace("http", "ws").trimEnd('/') + "/ws"

    private fun callClient(action: String, fill: (JsonObject) -> Unit): JsonObject {
        val scenario = JsonObject()
        scenario.addProperty("action", action)
        fill(scenario)
        val args = JsonArray()
        args.add(scenario.toString())
        val raw = AppNative.call("runClient", args.toString())
        val envelope = gson.fromJson(raw, JsonObject::class.java)
            ?: error("Rust returned no JSON for $action")
        envelope.get("error")?.let { error("Rust error for $action: ${it.asString}") }
        envelope.get("panic")?.let { error("Rust panic for $action: ${it.asString}") }
        val ok = envelope.get("ok")
        if (ok == null || !ok.isJsonPrimitive) error("Rust returned no result for $action")
        return gson.fromJson(ok.asString, JsonObject::class.java)
            ?: error("Rust returned invalid result JSON for $action")
    }
}
