package com.aacheck.app.core

import android.content.Context
import com.aacheck.app.BuildConfig
import com.aacheck.app.data.ApiService
import com.aacheck.app.data.Repository
import com.aacheck.app.data.WsClient
import com.google.gson.Gson
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.logging.HttpLoggingInterceptor
import retrofit2.Retrofit
import retrofit2.converter.gson.GsonConverterFactory
import java.util.concurrent.TimeUnit

/**
 * 后端地址由 BuildConfig.BASE_URL 提供，默认是 http://10.0.2.2:8080/（模拟器访问宿主机）。
 * - 真机局域网：./gradlew installDebug -PbaseUrl=http://192.168.1.10:8080/
 * - 本地后端：rust/backend/start.sh 启动后，真机用 Mac 局域网 IP
 * 也可设置环境变量 AA_CHECK_BASE_URL；地址必须保留尾斜杠（Retrofit 要求）。
 */
object ServerConfig {
    var baseUrl: String = BuildConfig.BASE_URL
    val wsUrl: String get() = RustBridge.wsUrl()

    fun absoluteUrl(pathOrUrl: String?): String? = RustBridge.absoluteUrl(pathOrUrl)
}

class AppContainer(context: Context) {
    val tokenStore = TokenStore(context)

    private val gson = Gson()

    private val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(20, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(60, TimeUnit.SECONDS)
        .addInterceptor { chain ->
            val token = tokenStore.token
            val req = if (token != null) {
                chain.request().newBuilder()
                    .addHeader("Authorization", "Bearer $token")
                    .build()
            } else chain.request()
            chain.proceed(req)
        }
        .addInterceptor(HttpLoggingInterceptor().apply { level = HttpLoggingInterceptor.Level.BASIC })
        .build()

    val api: ApiService = Retrofit.Builder()
        .baseUrl(ServerConfig.baseUrl)
        .client(client)
        .addConverterFactory(GsonConverterFactory.create(gson))
        .build()
        .create(ApiService::class.java)

    val repository = Repository(api, tokenStore)
    val wsClient = WsClient(tokenStore)
}
