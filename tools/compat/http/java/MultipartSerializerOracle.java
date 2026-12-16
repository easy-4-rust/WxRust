import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import org.apache.hc.client5.http.entity.mime.HttpMultipartMode;
import org.apache.hc.client5.http.entity.mime.InputStreamBody;
import org.apache.hc.client5.http.entity.mime.MultipartEntityBuilder;
import org.apache.hc.core5.http.ContentType;
import org.apache.hc.core5.http.HttpEntity;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HexFormat;

/**
 * Deterministic serializer oracle for Apache HttpClient 5.5.2.
 *
 * This deliberately uses MultipartEntityBuilder.setBoundary() only in a
 * serializer probe. Production WxJava does not set a boundary; it generates
 * one randomly. This class captures the exact entity bytes for a fixed
 * boundary so the Rust serializer can be tested without normalizing bytes.
 */
public final class MultipartSerializerOracle {
  private static String serialize(JsonObject input) throws Exception {
    String id = input.get("id").getAsString();
    String boundary = input.get("boundary").getAsString();
    String fileFieldName = input.get("file_field_name").getAsString();
    String fileName = input.get("file_name").getAsString();
    byte[] fileBytes = HexFormat.of().parseHex(input.get("file_bytes_hex").getAsString());

    InputStreamBody filePart = new InputStreamBody(
        new ByteArrayInputStream(fileBytes),
        ContentType.DEFAULT_BINARY,
        fileName,
        fileBytes.length);

    MultipartEntityBuilder builder = MultipartEntityBuilder.create()
        .addPart(fileFieldName, filePart)
        .setMode(HttpMultipartMode.EXTENDED)
        .setBoundary(boundary);

    JsonArray fields = input.getAsJsonArray("form_fields");
    if (fields != null) {
      for (JsonElement fieldElement : fields) {
        JsonArray pair = fieldElement.getAsJsonArray();
        if (pair.size() != 2) throw new IllegalArgumentException("form field must be [name, value]");
        builder.addTextBody(
            pair.get(0).getAsString(),
            pair.get(1).getAsString(),
            ContentType.TEXT_PLAIN.withCharset("UTF-8"));
      }
    }

    HttpEntity entity = builder.build();
    ByteArrayOutputStream output = new ByteArrayOutputStream();
    entity.writeTo(output);
    byte[] body = output.toByteArray();

    JsonObject result = new JsonObject();
    result.addProperty("id", id);
    result.addProperty("content_type", entity.getContentType());
    result.addProperty("content_length", entity.getContentLength());
    result.addProperty("body_length", body.length);
    result.addProperty("body_hex", HexFormat.of().formatHex(body));
    return result.toString();
  }

  public static void main(String[] args) throws Exception {
    if (args.length != 1) throw new IllegalArgumentException("expected JSONL fixture path");
    for (String line : Files.readAllLines(Path.of(args[0]), StandardCharsets.UTF_8)) {
      if (!line.isBlank()) System.out.println(serialize(JsonParser.parseString(line).getAsJsonObject()));
    }
  }
}
