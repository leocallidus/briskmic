(function () {
  'use strict';

  var meta = document.querySelector('meta[name="briskmic-base"]');
  var base = meta && meta.content ? meta.content : '/';
  if (base.charAt(base.length - 1) !== '/') base += '/';
  var indexUrl = base + 'docs/search-index.json';
  var tocUrl = base + 'docs/toc.html';

  function normalize(value) {
    return String(value || '')
      .normalize('NFC')
      .toLowerCase()
      .replace(/ё/g, 'е');
  }

  function tokenize(value) {
    var matches = normalize(value).match(/[\p{L}\p{N}]+/gu);
    return matches || [];
  }

  function escapeRegExp(value) {
    return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  }

  function prefixMatches(tokens, queryToken) {
    for (var i = 0; i < tokens.length; i += 1) {
      if (tokens[i].indexOf(queryToken) === 0) return true;
    }
    return false;
  }

  function exactMatches(tokens, queryToken) {
    for (var i = 0; i < tokens.length; i += 1) {
      if (tokens[i] === queryToken) return true;
    }
    return false;
  }

  function prepareSections(raw) {
    if (!raw || raw.schema !== 1 || !Array.isArray(raw.sections)) {
      throw new Error('Некорректный формат индекса');
    }
    return raw.sections.map(function (section, order) {
      var headingTokens = tokenize((section.heading || '') + ' ' + (section.title || ''));
      var textTokens = tokenize(section.text || '');
      return {
        url: typeof section.url === 'string' ? section.url : '',
        title: typeof section.title === 'string' ? section.title : '',
        heading: typeof section.heading === 'string' ? section.heading : '',
        text: typeof section.text === 'string' ? section.text : '',
        order: order,
        headingTokens: headingTokens,
        textTokens: textTokens,
      };
    });
  }

  function scoreSection(section, words) {
    var total = 0;
    for (var i = 0; i < words.length; i += 1) {
      var word = words[i];
      var best = 0;
      if (exactMatches(section.headingTokens, word)) best = 5;
      else if (prefixMatches(section.headingTokens, word)) best = 3;
      else if (prefixMatches(section.textTokens, word)) best = 1;
      if (best === 0) return 0;
      total += best;
    }
    return total;
  }

  function searchSections(sections, query) {
    var words = tokenize(query).filter(function (word, index, all) {
      return all.indexOf(word) === index;
    });
    if (words.length === 0) return [];
    var scored = [];
    for (var i = 0; i < sections.length; i += 1) {
      var section = sections[i];
      var score = scoreSection(section, words);
      if (score > 0) scored.push({ section: section, score: score });
    }
    scored.sort(function (a, b) {
      if (b.score !== a.score) return b.score - a.score;
      return a.section.order - b.section.order;
    });
    return scored.map(function (entry) {
      return entry.section;
    });
  }

  function makeSnippet(text, words) {
    if (!text) return '';
    var normalized = normalize(text);
    var position = -1;
    for (var i = 0; i < words.length; i += 1) {
      var found = normalized.indexOf(words[i]);
      if (found >= 0 && (position < 0 || found < position)) position = found;
    }
    var start = 0;
    var end = Math.min(text.length, 180);
    if (position > 70) {
      start = Math.max(0, position - 60);
      end = Math.min(text.length, start + 200);
    }
    if (start > 0) {
      var space = text.indexOf(' ', start);
      if (space > 0 && space < start + 24) start = space + 1;
    }
    if (end < text.length) {
      var lastSpace = text.lastIndexOf(' ', end);
      if (lastSpace > start + 80) end = lastSpace;
    }
    var snippet = text.slice(start, end).trim();
    return (start > 0 ? '…' : '') + snippet + (end < text.length ? '…' : '');
  }

  function appendHighlighted(container, snippet, words) {
    if (!words.length) {
      container.textContent = snippet;
      return;
    }
    var regex;
    try {
      regex = new RegExp('(' + words.map(escapeRegExp).join('|') + ')', 'giu');
    } catch (error) {
      container.textContent = snippet;
      return;
    }
    var lastIndex = 0;
    var match;
    while ((match = regex.exec(snippet)) !== null) {
      if (match.index > lastIndex) {
        container.appendChild(document.createTextNode(snippet.slice(lastIndex, match.index)));
      }
      var mark = document.createElement('mark');
      mark.textContent = match[0];
      container.appendChild(mark);
      lastIndex = match.index + match[0].length;
      if (match[0].length === 0) regex.lastIndex += 1;
    }
    if (lastIndex < snippet.length) {
      container.appendChild(document.createTextNode(snippet.slice(lastIndex)));
    }
  }

  function runUi() {
    var toggle = document.getElementById('bm-search-toggle');
    var panel = document.getElementById('bm-search-panel');
    var input = document.getElementById('bm-search-input');
    var close = document.getElementById('bm-search-close');
    var status = document.getElementById('bm-search-status');
    var results = document.getElementById('bm-search-results');
    var hint = document.getElementById('bm-search-hint');
    if (!toggle || !panel || !input || !close || !status || !results) return;

    var sections = null;
    var loading = false;
    var loadError = false;
    var opened = false;
    var pendingQuery = '';
    var debounceTimer = null;

    function appendTocLink(container) {
      container.appendChild(document.createTextNode(' '));
      var link = document.createElement('a');
      link.href = tocUrl;
      link.textContent = 'Открыть оглавление';
      container.appendChild(link);
      container.appendChild(document.createTextNode('.'));
    }

    function setStatus(text, withTocLink) {
      status.textContent = text;
      if (withTocLink) appendTocLink(status);
    }

    function loadIndex() {
      if (sections || loading) return;
      loading = true;
      loadError = false;
      setStatus('Загрузка индекса поиска…', false);
      fetch(indexUrl, { credentials: 'same-origin' })
        .then(function (response) {
          if (!response.ok) throw new Error('HTTP ' + response.status);
          return response.json();
        })
        .then(function (raw) {
          sections = prepareSections(raw);
          loading = false;
          if (pendingQuery) renderResults(pendingQuery);
          else setStatus('', false);
        })
        .catch(function () {
          loading = false;
          loadError = true;
          setStatus('Не удалось загрузить индекс поиска.', true);
          results.replaceChildren();
        });
    }

    function renderResults(query) {
      var words = tokenize(query).filter(function (word, index, all) {
        return all.indexOf(word) === index;
      });
      results.replaceChildren();
      if (words.length === 0) {
        setStatus('', false);
        if (hint) hint.hidden = false;
        return;
      }
      if (hint) hint.hidden = true;
      if (loadError) {
        setStatus('Не удалось загрузить индекс поиска.', true);
        return;
      }
      if (!sections) {
        setStatus('Загрузка индекса поиска…', false);
        return;
      }
      var found = searchSections(sections, query);
      var limit = Math.min(found.length, 12);
      for (var i = 0; i < limit; i += 1) {
        var section = found[i];
        var li = document.createElement('li');
        li.className = 'bm-search-result';
        var link = document.createElement('a');
        link.href = base + 'docs/' + section.url;
        var title = document.createElement('span');
        title.className = 'bm-result-title';
        title.textContent = section.heading || section.title || 'Раздел';
        link.appendChild(title);
        if (section.title && section.title !== section.heading) {
          var chapter = document.createElement('span');
          chapter.className = 'bm-result-chapter';
          chapter.textContent = section.title;
          link.appendChild(chapter);
        }
        var snippet = document.createElement('span');
        snippet.className = 'bm-result-snippet';
        appendHighlighted(snippet, makeSnippet(section.text, words), words);
        link.appendChild(snippet);
        li.appendChild(link);
        results.appendChild(li);
      }
      if (found.length === 0) {
        setStatus('Ничего не найдено по запросу «' + query.trim() + '».', true);
      } else if (found.length > limit) {
        setStatus('Найдено ' + found.length + ' разделов; показаны первые ' + limit + '.', false);
      } else {
        setStatus('Найдено ' + found.length + ' ' + pluralResults(found.length) + '.', false);
      }
    }

    function pluralResults(n) {
      var mod10 = n % 10;
      var mod100 = n % 100;
      if (mod10 === 1 && mod100 !== 11) return 'раздел';
      if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) return 'раздела';
      return 'разделов';
    }

    function scheduleRender() {
      pendingQuery = input.value;
      if (debounceTimer) window.clearTimeout(debounceTimer);
      debounceTimer = window.setTimeout(function () {
        renderResults(input.value);
      }, 80);
    }

    function openPanel(focusInput) {
      panel.hidden = false;
      toggle.setAttribute('aria-expanded', 'true');
      opened = true;
      loadIndex();
      if (focusInput) input.focus();
    }

    function closePanel(returnFocus) {
      panel.hidden = true;
      toggle.setAttribute('aria-expanded', 'false');
      opened = false;
      if (returnFocus) toggle.focus();
    }

    toggle.addEventListener('click', function () {
      if (opened) closePanel(true);
      else openPanel(true);
    });
    close.addEventListener('click', function () {
      closePanel(true);
    });
    input.addEventListener('input', scheduleRender);
    input.addEventListener('keydown', function (event) {
      if (event.key === 'Escape') {
        event.preventDefault();
        closePanel(true);
      } else if (event.key === 'Enter') {
        event.preventDefault();
        if (debounceTimer) window.clearTimeout(debounceTimer);
        renderResults(input.value);
      }
    });
    document.addEventListener(
      'keydown',
      function (event) {
        if (event.key === 'Escape' && opened) {
          event.preventDefault();
          closePanel(true);
          return;
        }
        if (event.ctrlKey || event.metaKey || event.altKey) return;
        var target = event.target;
        var tag = target && target.tagName ? target.tagName.toLowerCase() : '';
        if (tag === 'input' || tag === 'textarea' || tag === 'select' || (target && target.isContentEditable)) return;
        if (event.key === '/' || event.key === 's' || event.key === 'S') {
          event.preventDefault();
          openPanel(true);
        }
      },
      true,
    );
  }

  window.__briskmicSearch = {
    normalize: normalize,
    tokenize: tokenize,
    prepareSections: prepareSections,
    searchSections: searchSections,
    makeSnippet: makeSnippet,
  };

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', runUi);
  } else {
    runUi();
  }
})();
