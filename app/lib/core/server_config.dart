import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

const String defaultApiBaseUrl = String.fromEnvironment(
  'API_BASE_URL',
  defaultValue: 'http://127.0.0.1:8080',
);

abstract class ServerUrlStore {
  Future<String?> read();
  Future<void> write(String url);
}

class SecureServerUrlStore implements ServerUrlStore {
  const SecureServerUrlStore();

  static const _key = 'app_api_base_url';
  static const _storage = FlutterSecureStorage();

  @override
  Future<String?> read() => _storage.read(key: _key);

  @override
  Future<void> write(String url) => _storage.write(key: _key, value: url);
}

/// 校验服务器地址：仅允许 http/https，且必须有主机名。
/// [requireHttps] 为 true（发布版本默认）时拒绝明文 http。
String? validateServerUrl(String value, {bool requireHttps = false}) {
  final text = value.trim();
  if (text.isEmpty) return '请输入服务器地址';
  if (RegExp(r'\s').hasMatch(text)) return '服务器地址不能包含空格';
  final uri = Uri.tryParse(text);
  if (uri == null || (uri.scheme != 'http' && uri.scheme != 'https')) {
    return '服务器地址需以 http:// 或 https:// 开头';
  }
  if (requireHttps && uri.scheme == 'http') {
    return '发布版本仅支持 HTTPS，请使用 https:// 地址';
  }
  if (uri.host.isEmpty) return '请输入有效的主机地址';
  if (uri.hasQuery || uri.hasFragment) return '服务器地址不能包含查询参数或锚点';
  return null;
}

String normalizeServerUrl(String value) {
  var text = value.trim();
  while (text.endsWith('/') && !text.endsWith('://')) {
    text = text.substring(0, text.length - 1);
  }
  return text;
}

/// 运行时 API 服务器地址（持久化到安全存储；编译期 `API_BASE_URL` 为默认值）。
class ServerConfig extends ChangeNotifier {
  ServerConfig({
    String defaultUrl = defaultApiBaseUrl,
    ServerUrlStore? store,
    bool? requireHttps,
  })  : _defaultUrl = normalizeServerUrl(defaultUrl),
        _baseUrl = normalizeServerUrl(defaultUrl),
        _store = store ?? const SecureServerUrlStore(),
        _requireHttps = requireHttps ?? kReleaseMode;

  final String _defaultUrl;
  final ServerUrlStore _store;
  final bool _requireHttps;
  String _baseUrl;

  String get baseUrl => _baseUrl;
  String get defaultBaseUrl => _defaultUrl;

  /// 发布版本默认禁止明文 http（Android release 清单也不允许 cleartext）。
  bool get requireHttps => _requireHttps;

  Future<void> load() async {
    try {
      final stored = await _store.read();
      if (stored == null ||
          validateServerUrl(stored, requireHttps: _requireHttps) != null) {
        return;
      }
      final normalized = normalizeServerUrl(stored);
      if (normalized == _baseUrl) return;
      _baseUrl = normalized;
      notifyListeners();
    } catch (_) {
      // 安全存储不可用时沿用默认地址
    }
  }

  Future<void> setBaseUrl(String value) async {
    final error = validateServerUrl(value, requireHttps: _requireHttps);
    if (error != null) throw ArgumentError.value(value, 'value', error);
    final normalized = normalizeServerUrl(value);
    _baseUrl = normalized;
    notifyListeners();
    try {
      await _store.write(normalized);
    } catch (_) {
      // 写盘失败仍保留本次运行时的新地址
    }
  }
}

final serverConfigProvider = Provider<ServerConfig>((ref) => ServerConfig());
