import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import 'auth_repository.dart';

class CaptchaInput {
  const CaptchaInput({
    required this.enabled,
    required this.captchaId,
    required this.captcha,
  });

  const CaptchaInput.disabled()
      : enabled = false,
        captchaId = '',
        captcha = '';

  final bool enabled;
  final String captchaId;
  final Object? captcha;

  bool get hasAnswer => captcha is String ? captcha.toString().isNotEmpty : captcha != null;
}

/// 把验证码输入转成后端的 poster `Answer` JSON 形状。
/// 纯数字按类型映射为 `{"Slider": n}` / `{"Rotate": n}`，JSON 输入原样透传，
/// 坐标列表映射为 `{"Click": [...]}`。
Object? encodeCaptchaAnswer(String? type, String raw) {
  final text = raw.trim();
  if (text.isEmpty) return '';
  try {
    final decoded = jsonDecode(text);
    if (decoded is num) {
      final kind = (type ?? '').toLowerCase();
      return {kind.contains('rotate') ? 'Rotate' : 'Slider': decoded.toDouble()};
    }
    if (decoded is List) return {'Click': decoded};
    return decoded;
  } on FormatException {
    // shortcut: 文字答案原样提交（触发 captcha_invalid）；点击/滑动交互式验证码 UI 后续再做
    return text;
  }
}

class CaptchaField extends StatefulWidget {
  const CaptchaField({
    super.key,
    required this.repository,
    required this.onChanged,
    this.onUserEdit,
    this.errorText,
    this.resetToken = 0,
  });

  final AuthRepository repository;
  final ValueChanged<CaptchaInput> onChanged;
  final VoidCallback? onUserEdit;
  final String? errorText;
  final int resetToken;

  @override
  State<CaptchaField> createState() => _CaptchaFieldState();
}

class _CaptchaFieldState extends State<CaptchaField> {
  final _answer = TextEditingController();
  CaptchaInfo? _info;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(CaptchaField oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.resetToken != widget.resetToken) {
      _answer.clear();
      _load();
    }
  }

  @override
  void dispose() {
    _answer.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    CaptchaInfo info;
    try {
      info = await widget.repository.fetchCaptcha();
    } catch (_) {
      info = const CaptchaInfo.disabled();
    }
    if (!mounted) return;
    setState(() => _info = info);
    widget.onChanged(_inputFor(info, _answer.text));
  }

  CaptchaInput _inputFor(CaptchaInfo info, String raw) {
    if (!info.enabled) return const CaptchaInput.disabled();
    return CaptchaInput(
      enabled: true,
      captchaId: info.captchaId ?? '',
      captcha: encodeCaptchaAnswer(info.type, raw),
    );
  }

  void _onAnswerChanged(String value) {
    final info = _info;
    if (info == null) return;
    widget.onUserEdit?.call();
    widget.onChanged(_inputFor(info, value));
  }

  @override
  Widget build(BuildContext context) {
    final info = _info;
    if (info == null || !info.enabled) return const SizedBox.shrink();
    final image = _decodeImage(info.image);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (image != null)
          Image.memory(
            image,
            height: 72,
            fit: BoxFit.contain,
            errorBuilder: (_, _, _) => const SizedBox(height: 72),
          ),
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              child: TextField(
                key: const Key('captcha_answer'),
                controller: _answer,
                onChanged: _onAnswerChanged,
                decoration: InputDecoration(
                  labelText: '验证码',
                  errorText: widget.errorText,
                ),
              ),
            ),
            IconButton(
              tooltip: '刷新验证码',
              icon: const Icon(Icons.refresh),
              onPressed: _load,
            ),
          ],
        ),
      ],
    );
  }
}

Uint8List? _decodeImage(String? image) {
  if (image == null || image.isEmpty) return null;
  final comma = image.indexOf(',');
  final payload =
      image.startsWith('data:') && comma != -1 ? image.substring(comma + 1) : image;
  try {
    return base64Decode(payload);
  } catch (_) {
    return null;
  }
}
