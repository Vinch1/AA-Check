/**
 * Bridge-only stand-in for `com.aacheck.common.ApiException`: the original constructor takes
 * (HttpStatus, String), while the generated error wrapper needs a (String) constructor to
 * recreate the exception type the recorder saw. The Rust port returns `ApiException: <message>`.
 */
public class ApiException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    public ApiException(String message) {
        super(message);
    }
}
