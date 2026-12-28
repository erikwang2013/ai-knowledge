import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/api_client.dart';
import 'kb_repository.dart';
import 'models.dart';

class ChunkEditOutcome {
  const ChunkEditOutcome.saved(this.chunk) : reload = false;

  const ChunkEditOutcome.reload() : chunk = null, reload = true;

  final ChunkInfo? chunk;
  final bool reload;
}

class ChunkEditSheet extends ConsumerStatefulWidget {
  const ChunkEditSheet({super.key, required this.chunk});

  final ChunkInfo chunk;

  @override
  ConsumerState<ChunkEditSheet> createState() => _ChunkEditSheetState();
}

class _ChunkEditSheetState extends ConsumerState<ChunkEditSheet> {
  late final TextEditingController _content;
  bool _busy = false;
  bool _conflict = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    _content = TextEditingController(text: widget.chunk.content)
      ..addListener(_onChanged);
  }

  void _onChanged() => setState(() {});

  @override
  void dispose() {
    _content.dispose();
    super.dispose();
  }

  bool get _canSave {
    final text = _content.text.trim();
    return !_busy &&
        !_conflict &&
        text.isNotEmpty &&
        text != widget.chunk.content.trim();
  }

  Future<void> _save() async {
    if (!_canSave) return;
    FocusScope.of(context).unfocus();
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final updated = await ref
          .read(kbRepositoryProvider)
          .updateChunk(
            widget.chunk.id,
            content: _content.text.trim(),
            expectedContentHash: widget.chunk.contentHash,
          );
      if (!mounted) return;
      Navigator.of(context).pop(ChunkEditOutcome.saved(updated));
    } on ApiException catch (e) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        if (e.err == 'chunk.version_conflict') {
          _conflict = true;
        } else {
          _error = kbErrorMessage(e);
        }
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = kbErrorMessage(e);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final insets = MediaQuery.viewInsetsOf(context).bottom;
    final errorStyle = TextStyle(color: Theme.of(context).colorScheme.error);
    return PopScope(
      canPop: !_busy,
      child: Padding(
        padding: EdgeInsets.only(bottom: insets),
        child: SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 16),
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          '编辑分块',
                          style: Theme.of(context).textTheme.titleMedium,
                        ),
                      ),
                      IconButton(
                        key: const Key('chunk_edit_close'),
                        tooltip: '关闭',
                        onPressed: _busy
                            ? null
                            : () => Navigator.of(context).pop(),
                        icon: const Icon(Icons.close),
                      ),
                    ],
                  ),
                  if (widget.chunk.headingPath.isNotEmpty) ...[
                    Text(
                      widget.chunk.headingPath,
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                    const SizedBox(height: 8),
                  ],
                  TextField(
                    key: const Key('chunk_edit_content_field'),
                    controller: _content,
                    enabled: !_busy && !_conflict,
                    minLines: 6,
                    maxLines: 12,
                    decoration: const InputDecoration(labelText: '内容'),
                  ),
                  if (_conflict) ...[
                    const SizedBox(height: 8),
                    Text(
                      '该分块已被他人修改',
                      key: const Key('chunk_edit_conflict'),
                      style: errorStyle,
                    ),
                    const SizedBox(height: 8),
                    OutlinedButton(
                      key: const Key('chunk_edit_reload'),
                      onPressed: () =>
                          Navigator.of(context)
                              .pop(const ChunkEditOutcome.reload()),
                      child: const Text('重新加载'),
                    ),
                  ],
                  if (_error != null) ...[
                    const SizedBox(height: 8),
                    Text(
                      _error!,
                      key: const Key('chunk_edit_error'),
                      style: errorStyle,
                    ),
                  ],
                  const SizedBox(height: 12),
                  FilledButton(
                    key: const Key('chunk_edit_save'),
                    onPressed: _canSave ? _save : null,
                    child: Text(_busy ? '保存中…' : '保存'),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class ChunkCreateSheet extends ConsumerStatefulWidget {
  const ChunkCreateSheet({super.key, required this.docId});

  final String docId;

  @override
  ConsumerState<ChunkCreateSheet> createState() => _ChunkCreateSheetState();
}

class _ChunkCreateSheetState extends ConsumerState<ChunkCreateSheet> {
  final _content = TextEditingController();
  final _heading = TextEditingController();
  bool _busy = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    _content.addListener(_onChanged);
  }

  void _onChanged() => setState(() {});

  @override
  void dispose() {
    _content.dispose();
    _heading.dispose();
    super.dispose();
  }

  bool get _canSubmit => !_busy && _content.text.trim().isNotEmpty;

  Future<void> _submit() async {
    if (!_canSubmit) return;
    FocusScope.of(context).unfocus();
    final heading = _heading.text.trim();
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final created = await ref
          .read(kbRepositoryProvider)
          .createChunk(
            widget.docId,
            content: _content.text.trim(),
            headingPath: heading.isEmpty ? null : heading,
          );
      if (!mounted) return;
      Navigator.of(context).pop(created);
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = kbErrorMessage(e);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final insets = MediaQuery.viewInsetsOf(context).bottom;
    return PopScope(
      canPop: !_busy,
      child: Padding(
        padding: EdgeInsets.only(bottom: insets),
        child: SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 16),
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          '新增分块',
                          style: Theme.of(context).textTheme.titleMedium,
                        ),
                      ),
                      IconButton(
                        key: const Key('chunk_add_close'),
                        tooltip: '关闭',
                        onPressed: _busy
                            ? null
                            : () => Navigator.of(context).pop(),
                        icon: const Icon(Icons.close),
                      ),
                    ],
                  ),
                  TextField(
                    key: const Key('chunk_add_content_field'),
                    controller: _content,
                    enabled: !_busy,
                    minLines: 5,
                    maxLines: 10,
                    decoration: const InputDecoration(labelText: '内容'),
                  ),
                  const SizedBox(height: 12),
                  TextField(
                    key: const Key('chunk_add_heading_field'),
                    controller: _heading,
                    enabled: !_busy,
                    decoration: const InputDecoration(
                      labelText: '标题路径（可选）',
                      hintText: '第一章 / 概述',
                    ),
                  ),
                  if (_error != null) ...[
                    const SizedBox(height: 8),
                    Text(
                      _error!,
                      key: const Key('chunk_add_error'),
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                  ],
                  const SizedBox(height: 12),
                  FilledButton(
                    key: const Key('chunk_add_confirm'),
                    onPressed: _canSubmit ? _submit : null,
                    child: Text(_busy ? '提交中…' : '新增'),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
