import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

abstract class TokenStore {
  Future<String?> read();
  Future<void> write(String token);
  Future<void> delete();
}

class SecureTokenStore implements TokenStore {
  const SecureTokenStore();

  static const _key = 'app_auth_token';
  static const _storage = FlutterSecureStorage();

  @override
  Future<String?> read() => _storage.read(key: _key);

  @override
  Future<void> write(String token) => _storage.write(key: _key, value: token);

  @override
  Future<void> delete() => _storage.delete(key: _key);
}

/// Holds the bearer token (persisted in secure storage) and the selected org
/// (memory only in v1). Notifies listeners so the router can react to
/// login/logout/401 session clears.
class Session extends ChangeNotifier {
  Session({TokenStore? store}) : _store = store ?? const SecureTokenStore();

  final TokenStore _store;
  String? _token;
  String? _currentOrgId;

  String? get token => _token;
  String? get currentOrgId => _currentOrgId;
  bool get isAuthenticated => _token != null && _token!.isNotEmpty;

  Future<void> load() async {
    try {
      _token = await _store.read();
    } catch (_) {
      // 安全存储不可用时按未登录处理
      _token = null;
    }
    notifyListeners();
  }

  Future<void> setToken(String token) async {
    _token = token;
    notifyListeners();
    try {
      await _store.write(token);
    } catch (_) {
      // 写盘失败仍保留本次会话的内存 token
    }
  }

  Future<void> clear() async {
    _token = null;
    _currentOrgId = null;
    notifyListeners();
    try {
      await _store.delete();
    } catch (_) {
      // 内存会话已清，忽略存储删除失败
    }
  }

  void switchOrg(String orgId) {
    if (_currentOrgId == orgId) return;
    _currentOrgId = orgId;
    notifyListeners();
  }
}

final sessionProvider = Provider<Session>((ref) => Session());
