import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/server_config.dart';

class ServerSettingsButton extends ConsumerWidget {
  const ServerSettingsButton({super.key, this.onSaved});

  final VoidCallback? onSaved;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    return TextButton.icon(
      key: const Key('server_settings_button'),
      onPressed: () async {
        final config = ref.read(serverConfigProvider);
        final saved = await showDialog<bool>(
          context: context,
          builder: (_) => _ServerSettingsDialog(config: config),
        );
        if (saved == true) onSaved?.call();
      },
      icon: const Icon(Icons.dns_outlined, size: 18),
      label: const Text('API 域名设置'),
    );
  }
}

class _ServerSettingsDialog extends StatefulWidget {
  const _ServerSettingsDialog({required this.config});

  final ServerConfig config;

  @override
  State<_ServerSettingsDialog> createState() => _ServerSettingsDialogState();
}

class _ServerSettingsDialogState extends State<_ServerSettingsDialog> {
  late final TextEditingController _controller;
  String? _error;
  bool _saving = false;

  @override
  void initState() {
    super.initState();
    _controller = TextEditingController(text: widget.config.baseUrl);
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (_saving) return;
    final error = validateServerUrl(
      _controller.text,
      requireHttps: widget.config.requireHttps,
    );
    if (error != null) {
      setState(() => _error = error);
      return;
    }
    setState(() {
      _saving = true;
      _error = null;
    });
    await widget.config.setBaseUrl(_controller.text);
    if (!mounted) return;
    Navigator.of(context).pop(true);
  }

  @override
  Widget build(BuildContext context) {
    final requireHttps = widget.config.requireHttps;
    return AlertDialog(
      title: const Text('API 接口域名设置'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          TextField(
            key: const Key('server_url_field'),
            controller: _controller,
            autofocus: true,
            autocorrect: false,
            keyboardType: TextInputType.url,
            textInputAction: TextInputAction.done,
            decoration: InputDecoration(
              labelText: 'API 接口域名 / 地址',
              hintText: requireHttps
                  ? 'https://kb.example.com'
                  : 'http://127.0.0.1:8080',
              helperText: requireHttps
                  ? '发布版本仅支持 HTTPS，请使用 https:// 地址'
                  : '支持 https://域名[:端口][/前缀]，本地调试可用 http://',
              errorText: _error,
            ),
            onChanged: (_) {
              if (_error != null) setState(() => _error = null);
            },
            onSubmitted: (_) => _save(),
          ),
        ],
      ),
      actions: [
        TextButton(
          key: const Key('server_url_cancel'),
          onPressed: _saving ? null : () => Navigator.of(context).pop(false),
          child: const Text('取消'),
        ),
        FilledButton(
          key: const Key('server_url_save'),
          onPressed: _saving ? null : _save,
          child: _saving
              ? const SizedBox(
                  width: 16,
                  height: 16,
                  child: CircularProgressIndicator(strokeWidth: 2),
                )
              : const Text('保存'),
        ),
      ],
    );
  }
}
