import com.fasterxml.jackson.databind.ObjectMapper;
import com.github.binarywang.wxpay.bean.request.WxPayOrderQueryV3Request;
import com.google.gson.Gson;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import cn.binarywang.wx.miniapp.bean.express.WxMaExpressPrinter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.LinkedHashSet;
import java.util.Set;
import me.chanjar.weixin.aispeech.bean.dialog.AispeechApiResponse;
import me.chanjar.weixin.cp.bean.msgaudit.WxCpChatDatas;
import me.chanjar.weixin.mp.bean.tag.WxUserTag;
import me.chanjar.weixin.open.bean.WxOpenComponentAccessToken;
import me.chanjar.weixin.qidian.bean.dial.IVRDialResponse;

/** 读取编译后的 WxJava 数据类，生成离线回归期望值。 */
public final class ModuleOracle {
    private static final Gson GSON = new Gson();
    private static final ObjectMapper JACKSON = new ObjectMapper();

    private static JsonElement execute(String module, String input) throws Exception {
        return switch (module) {
            case "pay" -> GSON.toJsonTree(GSON.fromJson(input, WxPayOrderQueryV3Request.class));
            case "cp" -> JsonParser.parseString(WxCpChatDatas.fromJson(input).toJson());
            case "mp" -> GSON.toJsonTree(WxUserTag.fromJson(input));
            case "miniapp" -> GSON.toJsonTree(WxMaExpressPrinter.fromJson(input));
            case "open" -> {
                WxOpenComponentAccessToken token = WxOpenComponentAccessToken.fromJson(input);
                JsonObject fields = new JsonObject();
                fields.addProperty("component_access_token", token.getComponentAccessToken());
                fields.addProperty("expires_in", token.getExpiresIn());
                yield fields;
            }
            case "channel", "store" -> {
                Class<?> type = module.equals("channel")
                    ? me.chanjar.weixin.channel.bean.order.OrderIdParam.class
                    : com.binarywang.wxjava.store.bean.order.OrderIdParam.class;
                yield JsonParser.parseString(JACKSON.writeValueAsString(JACKSON.readValue(input, type)));
            }
            case "aispeech" -> GSON.toJsonTree(GSON.fromJson(input, AispeechApiResponse.class));
            case "qidian" -> GSON.toJsonTree(IVRDialResponse.fromJson(input));
            default -> throw new IllegalArgumentException(module);
        };
    }

    public static void main(String[] args) throws Exception {
        Set<String> ids = new LinkedHashSet<>();
        try (var output = Files.newBufferedWriter(Path.of(args[1]))) {
            for (String line : Files.readAllLines(Path.of(args[0]))) {
                JsonObject row = JsonParser.parseString(line).getAsJsonObject();
                String id = row.get("id").getAsString();
                if (!ids.add(id)) {
                    throw new IllegalArgumentException(id);
                }
                JsonObject result = new JsonObject();
                result.addProperty("id", id);
                result.add("expected", execute(row.get("module").getAsString(), row.get("input").toString()));
                output.write(result.toString());
                output.write(10);
            }
        }
    }
}
