import cn.binarywang.wx.miniapp.api.impl.WxMaServiceImpl;
import cn.binarywang.wx.miniapp.config.impl.WxMaDefaultConfigImpl;
import com.google.gson.JsonParser;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.HexFormat;
import java.util.List;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;
import me.chanjar.weixin.common.bean.CommonUploadParam;
import me.chanjar.weixin.common.util.http.hc.DefaultHttpComponentsClientBuilder;
import me.chanjar.weixin.mp.api.impl.WxMpServiceImpl;
import me.chanjar.weixin.mp.config.impl.WxMpDefaultConfigImpl;

/** 固定使用回环地址，通过真实 WxJava 服务发出请求，保留 HC5 自行生成的随机边界。 */
public final class WireProbe {
    private static String sign(String target) {
        try {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec("fixture-key".getBytes(StandardCharsets.UTF_8), "HmacSHA256"));
            return HexFormat.of().formatHex(mac.doFinal(target.getBytes(StandardCharsets.UTF_8)));
        } catch (java.security.GeneralSecurityException ex) {
            throw new IllegalStateException(ex);
        }
    }

    public static void main(String[] args) throws Exception {
        String base = "http://127.0.0.1:" + Integer.parseInt(args[0]);
        String kind = args[1];
        var builder = DefaultHttpComponentsClientBuilder.get();
        builder.setUserAgent("WxCompat/1");
        builder.setRequestInterceptors(List.of((request, entity, context) -> {
            request.setHeader("Accept", "*/*");
            request.setHeader("Accept-Encoding", "gzip");
            if (request.getMethod().equals("GET")) {
                request.setHeader("X-Signature", sign(request.getRequestUri()));
            }
        }));
        String result;
        if (kind.equals("mp")) {
            var config = new WxMpDefaultConfigImpl();
            config.setAppId("app");
            config.setSecret("fixture");
            config.updateAccessToken("TOKEN", 7200);
            var mp = new WxMpServiceImpl();
            mp.setWxMpConfigStorage(config);
            result = mp.get(base + "/mp", "scene=wire");
        } else {
            var config = new WxMaDefaultConfigImpl();
            config.setAppid("app");
            config.setSecret("fixture");
            config.setApiHostUrl(base);
            config.updateAccessToken("TOKEN", 7200);
            var ma = new WxMaServiceImpl();
            ma.setWxMaConfig(config);
            if (kind.equals("miniapp")) {
                result = ma.get(base + "/miniapp", "scene=wire");
            } else {
                var input = JsonParser.parseString(new String(System.in.readAllBytes(), StandardCharsets.UTF_8))
                    .getAsJsonObject();
                var dir = Files.createTempDirectory("wx-wire-");
                var file = dir.resolve(input.get("file_name").getAsString()).normalize();
                if (!dir.equals(file.getParent())) {
                    throw new IllegalArgumentException("invalid filename");
                }
                try {
                    Files.write(file, HexFormat.of().parseHex(input.get("file_bytes_hex").getAsString()));
                    if (kind.equals("media")) {
                        result = ma.getMediaService().uploadMedia("image", file.toFile()).getMediaId();
                    } else {
                        var upload = CommonUploadParam.fromFile("media", file.toFile());
                        input.getAsJsonObject("form_fields").entrySet().forEach(entry ->
                            upload.addFormField(entry.getKey(), entry.getValue().getAsString()));
                        result = ma.upload(base + "/cgi-bin/media/upload?probe=multipart", upload);
                    }
                } finally {
                    Files.deleteIfExists(file);
                    Files.deleteIfExists(dir);
                }
            }
        }
        System.out.println("WIRE_RESULT=" + result);
    }
}
