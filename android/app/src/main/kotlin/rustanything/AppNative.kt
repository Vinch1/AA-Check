package rustanything

object AppNative {
    init {
        System.loadLibrary("app")
    }

    @JvmStatic
    external fun call(name: String, args: String): String
}
