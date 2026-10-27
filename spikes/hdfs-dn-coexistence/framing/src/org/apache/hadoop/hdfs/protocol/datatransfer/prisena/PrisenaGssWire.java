package org.apache.hadoop.hdfs.protocol.datatransfer.prisena;

import java.io.IOException;
import java.io.InputStream;

/** Internal bounded wire primitives; the public readers own terminal state. */
final class PrisenaGssWire {
  private PrisenaGssWire() {}
  enum Schema { READ, CLIENT, BASE, BLOCK, TOKEN, TRACE, CACHING, ACK, CONTROL, UNKNOWN }

  static int required(InputStream input) throws IOException {
    int b = input.read();
    if (b < 0) throw new IOException("GSS truncated input");
    return b;
  }

  static int length(InputStream input, int maximum) throws IOException {
    long value = 0;
    for (int i = 0; i < 5; i++) {
      int b = required(input);
      if (i == 4 && (b & 0xf0) != 0) throw new IOException("GSS invalid length");
      value |= (long)(b & 127) << (7 * i);
      if ((b & 128) == 0) {
        if (value > maximum) throw new IOException("GSS body limit");
        return (int)value;
      }
    }
    throw new IOException("GSS invalid length");
  }

  static byte[] body(InputStream input, int length) throws IOException {
    byte[] body = new byte[length];
    for (int at = 0; at < length;) {
      int count = input.read(body, at, length - at);
      if (count < 0) throw new IOException("GSS truncated body");
      if (count == 0) body[at++] = (byte)required(input);
      else at += count;
    }
    return body;
  }

  static void scan(byte[] body, Schema schema, PrisenaGssLimits limits) throws IOException {
    new Scan(body, schema, limits).run();
  }

  private static Schema nested(Schema schema, int field) {
    return switch (schema) {
      case READ -> switch (field) { case 1 -> Schema.CLIENT; case 5 -> Schema.CACHING; default -> Schema.UNKNOWN; };
      case CLIENT -> field == 1 ? Schema.BASE : Schema.UNKNOWN;
      case BASE -> switch (field) { case 1 -> Schema.BLOCK; case 2 -> Schema.TOKEN; case 3 -> Schema.TRACE; default -> Schema.UNKNOWN; };
      default -> Schema.UNKNOWN;
    };
  }

  private static final class Scan {
    private final byte[] body;
    private final int[] ends;
    private final int[] groups;
    private final Schema[] schemas;
    private final int maxTags;
    private int at;
    private int top;
    private int tags;

    Scan(byte[] body, Schema schema, PrisenaGssLimits limits) {
      this.body = body;
      ends = new int[limits.depth()];
      groups = new int[limits.depth()];
      schemas = new Schema[limits.depth()];
      ends[0] = body.length;
      schemas[0] = schema;
      maxTags = limits.tags();
    }

    private long u32(int end) throws IOException {
      long value = 0;
      for (int i = 0; i < 5; i++) {
        if (at == end) throw new IOException("GSS truncated varint");
        int b = body[at++] & 255;
        if (i == 4 && (b & 0xf0) != 0) throw new IOException("GSS varint overflow");
        value |= (long)(b & 127) << (7 * i);
        if ((b & 128) == 0) return value;
      }
      throw new IOException("GSS invalid varint");
    }

    private void scalar(int end) throws IOException {
      for (int i = 0; i < 10; i++) {
        if (at == end) throw new IOException("GSS truncated scalar");
        int b = body[at++] & 255;
        if (i == 9 && (b & 254) != 0) throw new IOException("GSS scalar overflow");
        if ((b & 128) == 0) return;
      }
      throw new IOException("GSS invalid scalar");
    }

    private void skip(int size, int end) throws IOException {
      if (size > end - at) throw new IOException("GSS field outside message");
      at += size;
    }

    private void push(int end, int group, Schema schema) throws IOException {
      if (top + 1 == ends.length) throw new IOException("GSS protobuf depth limit");
      ++top; ends[top] = end; groups[top] = group; schemas[top] = schema;
    }

    void run() throws IOException {
      while (true) {
        int end = ends[top];
        if (at == end) {
          if (groups[top] != 0) throw new IOException("GSS unclosed group");
          if (top == 0) return;
          --top; continue;
        }
        if (tags == maxTags) throw new IOException("GSS protobuf tag limit");
        ++tags;
        long tag = u32(end);
        int field = (int)(tag >>> 3);
        int wire = (int)(tag & 7);
        if (field == 0) throw new IOException("GSS invalid field number");
        if (schemas[top] == Schema.CONTROL && (field == 4 || field == 5 || field == 6)) {
          throw new IOException("GSS control extension refused");
        }
        switch (wire) {
          case 0 -> scalar(end);
          case 1 -> skip(8, end);
          case 2 -> {
            long length = u32(end);
            if (length > end - at) throw new IOException("GSS field outside message");
            Schema child = nested(schemas[top], field);
            if (child == Schema.UNKNOWN) at += (int)length;
            else push(at + (int)length, 0, child);
          }
          case 3 -> push(end, field, Schema.UNKNOWN);
          case 4 -> {
            if (top == 0 || groups[top] != field) throw new IOException("GSS unmatched group end");
            --top;
          }
          case 5 -> skip(4, end);
          default -> throw new IOException("GSS invalid wire type");
        }
      }
    }
  }
}
