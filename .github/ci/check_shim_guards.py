#!/usr/bin/env python3
"""Check that no exception can leave a C++ shim of oiio-sys unnoticed.

cxx wraps every bridge function that does not return Result in a noexcept
function, so an exception escaping its shim ends the process. This reads the
bridge declarations in oiio-sys/src/*.rs, finds the definition of each in the
C++ sources, and accepts it when one of these holds:

  guarded   the whole body is one statement, a call to detail::guarded<T> or
            detail::guarded_message (oiio-sys/src/ffi_guard.h), where T is the
            shim's return type and no argument can throw;
  noexcept  the definition and its declaration are marked noexcept, which
            states that nothing in the body can throw;
  Result    the bridge function returns Result, and cxx catches for it.

No function may call a guarded shim: the inner guard takes the exception, and
the caller never learns the reason.

Usage:
  check_shim_guards.py              check every file that is not in PENDING
  check_shim_guards.py FILE...      check these files, PENDING or not
  check_shim_guards.py --list       print the kind of every shim
  check_shim_guards.py --self-test  check the checker on known sources

Needs Python 3.8 or later and nothing else.
"""

import re
import sys
from pathlib import Path

SOURCES = Path(__file__).resolve().parents[2] / "oiio-sys" / "src"

# Files whose shims are not converted yet. Remove a file's line in the commit
# that converts it; a line that is no longer needed is an error.
PENDING = {
    "ffi_deepdata.cpp",
    "ffi_filesystem.cpp",
    "ffi_imagebuf.cpp",
    "ffi_imagebufalgo.cpp",
    "ffi_imagecache.cpp",
    "ffi_imageio.cpp",
    "ffi_texture.cpp",
    "ffi_typedesc.cpp",
}

# Signs that a body marked noexcept can throw after all. The list is a net for
# mistakes, not a proof: whoever marks a shim noexcept reads what it calls.
THROWING = re.compile(
    r"\bthrow\b|\bnew\b|\bmake_unique\b|\bmake_shared\b|\bstoi\b|\bto_string\b"
    r"|\berrorfmt\b|\bformat\s*\(|\bgeterror\b|\bustring\s*[({]"
    r"|\b(?:push_back|emplace|emplace_back|insert|resize|reserve|append)\s*\("
    r"|\bstd::(?:string|vector|map|function|regex)\b(?!\s*[&*])"
    r"|\brust::(?:String|Str)\s*[({](?!\s*[)}])"
)

GUARD = re.compile(
    r"\s*(?:return\s+)?(?:(?:oiio\s*::\s*)?detail\s*::\s*)"
    r"guarded(?P<message>_message)?\s*(?:<(?P<type>[^(){}]*)>\s*)?\("
)

# The arguments of a guard are evaluated outside its try block, so each has one
# of these forms, none of which runs code that can throw.
CHANNEL = re.compile(r"\w+|detail\s*::\s*(?:no_channel|library_error)")
OPERATION = re.compile(r'(?:"[^"]*"\s*)+')
CONSTANT = re.compile(r"-?\d[\w.]*|(?:\w+\s*::\s*)*[A-Za-z_]\w*")
HELPER_CALL = re.compile(r"(\w+)\s*\(\s*\)")
LAMBDA = re.compile(r"\[\s*&\s*\]\s*(?:\(\s*\)\s*)?(?:->[^(){}]*)?(?=\{)")


def blank_cpp(text):
    """Blank comments, literals and preprocessor lines, keeping positions."""

    def blank(match):
        found = match.group(0)
        if found[0] in "\"'" or found[0] == "R":
            inner = re.sub(r"[^\n]", " ", found[1:-1])
            return '"' + inner + '"'
        return re.sub(r"[^\n]", " ", found)

    text = re.sub(
        r'\bR"([^()\\\s]{0,16})\(.*?\)\1"'
        r"|//(?:\\\n|[^\n])*|/\*.*?\*/"
        r'|"(?:\\.|[^"\\\n])*"'
        r"|(?<![0-9A-Fa-f])'(?:\\.|[^'\\\n])+'",
        blank,
        text,
        flags=re.S,
    )
    return re.sub(r"^[ \t]*#(?:\\\n|[^\n])*", blank, text, flags=re.M)


def closing(text, opening):
    """The index of the bracket closing the one at `opening`."""
    pairs = {"(": ")", "{": "}", "[": "]"}
    depth = 0
    open_, close = text[opening], pairs[text[opening]]
    for index in range(opening, len(text)):
        if text[index] == open_:
            depth += 1
        elif text[index] == close:
            depth -= 1
            if depth == 0:
                return index
    raise ValueError(f"unbalanced {open_} at offset {opening}")


SIGNATURE = re.compile(r"(?P<result>[\w:<>,&*\s]*?)\b(?P<name>\w+)\s*\(")
NOT_FUNCTIONS = re.compile(r"\s*(?:typedef\s+)?(?:struct|class|union|enum)\b")
SCOPE = re.compile(r'\s*(?:inline\s+)?namespace\b|\s*extern\s*"\s*"\s*$')


def functions(text):
    """Every function defined or declared at namespace scope.

    Yields (name, line, result type, declarator tail, body or None).
    """
    text = blank_cpp(text)
    start = index = 0
    while index < len(text):
        character = text[index]
        if character == "(":
            index = closing(text, index) + 1
            continue
        if character == "{":
            head = text[start:index]
            if SCOPE.match(head):
                index += 1
                start = index
                continue
            end = closing(text, index)
            found = describe(text, start, head, text[index + 1 : end])
            if found:
                yield found
            elif not NOT_FUNCTIONS.match(head):
                # An initialiser; the statement goes on after it.
                index = end + 1
                continue
            index = end + 1
            start = index
            continue
        if character in ";}":
            found = describe(text, start, text[start:index], None)
            if found:
                yield found
            start = index + 1
        index += 1


def describe(text, start, head, body):
    if NOT_FUNCTIONS.match(head):
        return None
    head_at = 0
    template = re.match(r"\s*template\s*<", head)
    if template:
        depth = 0
        for head_at in range(template.end() - 1, len(head)):
            depth += {"<": 1, ">": -1}.get(head[head_at], 0)
            if depth == 0:
                head_at += 1
                break
    match = SIGNATURE.match(head, head_at)
    if not match or not match.group("result").strip():
        return None
    opening = match.end() - 1
    tail = head[closing(head, opening) + 1 :]
    line = text.count("\n", 0, start + match.start("name")) + 1
    return match["name"], line, match["result"].strip(), tail, body


def bridge_functions(text):
    """Every function declared in a bridge: name -> whether it is a Result."""
    text = re.sub(r"//[^\n]*", "", text)
    found = {}
    for module in re.finditer(r"#\[cxx::bridge", text):
        opening = text.index("{", module.end())
        for block in re.finditer(
            r'extern\s+"C\+\+"\s*\{', text[opening : closing(text, opening)]
        ):
            at = opening + block.end() - 1
            body = text[at : closing(text, at)]
            for function in re.finditer(r"\bfn\s+(\w+)\s*([^;]*);", body):
                returns = function[2].rpartition("->")[2].strip()
                found[function[1]] = returns.startswith("Result<")
    return found


def is_noexcept(tail):
    """Whether a bare noexcept is there. A condition can evaluate to false."""
    return re.search(r"\bnoexcept\b(?!\s*\()", tail) is not None


def same_type(one, other):
    def plain(text):
        text = re.sub(r"\b(?:static|inline)\b", " ", text)
        return re.sub(r"\s*([<>,&*:])\s*", r"\1", " ".join(text.split()))

    return plain(one) == plain(other)


def split_arguments(text):
    """The arguments before the lambda, and the text from the lambda on."""
    before = []
    start = index = 0
    while index < len(text):
        character = text[index]
        if character == "[" and not text[start:index].strip():
            return before, text[index:].strip()
        if character in "([{":
            index = closing(text, index)
        elif character == ",":
            before.append(text[start:index].strip())
            start = index + 1
        index += 1
    return before + [text[start:].strip()], ""


def judge_arguments(text, is_message, nothrow):
    """What is wrong with the arguments of a guard, or None.

    `nothrow` holds the names of the functions marked noexcept.
    """
    before, body = split_arguments(text)
    found = LAMBDA.match(body)
    if not found or closing(body, found.end()) != len(body) - 1:
        return "the last argument must be a lambda that captures [&]"
    if not is_message:
        if not before or not CHANNEL.fullmatch(before.pop(0)):
            return "the channel must be a plain name or a detail:: constant"
    if not before or not OPERATION.fullmatch(before.pop(0)):
        return "the operation must be a string literal"
    if not before:
        return None
    call = HELPER_CALL.fullmatch(before[0])
    if (
        is_message
        or len(before) > 1
        or not (call[1] in nothrow if call else CONSTANT.fullmatch(before[0]))
    ):
        return (
            "the fallback must be a constant, or a call without arguments to "
            "a function marked noexcept"
        )
    return None


def judge(result, tail, body, nothrow=frozenset()):
    """The kind of a shim, and what is wrong with it if anything is."""
    guard = GUARD.match(body)
    if guard:
        end = closing(body, guard.end() - 1)
        if not re.fullmatch(r"\s*;\s*", body[end + 1 :]):
            return "unguarded", "code outside the guarded call"
        type_ = "rust::String" if guard["message"] else guard["type"]
        if type_ is None or not same_type(type_, result):
            return "unguarded", (
                f"the guard must name the return type, `{' '.join(result.split())}`"
            )
        problem = judge_arguments(
            body[guard.end() : end], guard["message"], nothrow
        )
        return ("unguarded", problem) if problem else ("guarded", None)
    if is_noexcept(tail):
        sign = THROWING.search(body)
        if sign:
            return "noexcept", f"marked noexcept, yet uses `{sign[0].strip()}`"
        return "noexcept", None
    return "unguarded", "neither guarded nor noexcept"


def shim_calls(body, shims):
    """The names in `shims` that `body` calls, members and OIIO:: aside."""
    calls = re.findall(r"(?<![\w.:>])(?:oiio\s*::\s*)?(\w+)\s*\(", body)
    return sorted(shims.intersection(calls))


def check(bridges, sources, headers):
    """Judge every shim.

    Takes file name -> text for each. Returns (shims, errors), the first as
    (file, line, name, kind), the second as file -> messages.
    """
    declared = {}
    for name, text in bridges.items():
        declared.update(bridge_functions(text))
    promised, marked = {}, {}
    for text in headers.values():
        for name, _, _, tail, body in functions(text):
            marked.setdefault(name, set()).add(is_noexcept(tail))
            if body is None:
                promised.setdefault(name, set()).add(is_noexcept(tail))
    for text in sources.values():
        for name, _, _, tail, _ in functions(text):
            marked.setdefault(name, set()).add(is_noexcept(tail))
    nothrow = {name for name, marks in marked.items() if marks == {True}}
    guarded = {
        name
        for name, is_result in declared.items()
        if not is_result and name not in nothrow
    }

    shims, errors, defined = [], {}, set()
    for file, text in sorted(sources.items()):
        problems = errors.setdefault(file, [])
        for name, line, result, tail, body in functions(text):
            if body is None:
                continue
            problems.extend(
                f"{file}:{line}: {name}: calls the shim `{called}`, whose guard "
                "hides the exception; share a helper that is no shim"
                for called in shim_calls(body, guarded)
            )
            if name not in declared:
                continue
            defined.add(name)
            if declared[name]:
                kind, problem = "Result", None
            else:
                kind, problem = judge(result, tail, body, nothrow)
            if is_noexcept(tail) not in promised.get(name, {is_noexcept(tail)}):
                problem = "noexcept in only one of the header and the source"
            shims.append((file, line, name, kind))
            if problem:
                problems.append(f"{file}:{line}: {name}: {problem}")
    missing = sorted(set(declared) - defined)
    if missing:
        errors.setdefault("bridge", []).extend(
            f"{name}: declared in a bridge, and no definition was found"
            for name in missing
        )
    return shims, errors


SELF_TEST_BRIDGE = """
#[cxx::bridge(namespace = oiio)]
mod ffi {
    unsafe extern "C++" {
        include!("x.h");
        // pub fn commented_out();
        pub type T;
        pub fn shim(t: &T, name: &str) -> i32;
    }
}
"""

# (what the source shows, the definition, part of the expected complaint or
# None for a source that must pass)
SELF_TEST = [
    ("a guarded body",
     'int shim(const T& t) { return detail::guarded<int>(t, "x", -1, [&] '
     "{ if (t) { return 1; } return t.f(); }); }", None),
    ("a void guarded body",
     'void shim(T& t) { detail::guarded<void>(t, "x", [&] { t.f(); }); }',
     None),
    ("a guarded message",
     'rust::String shim(T& t) { return detail::guarded_message("x", [&] '
     "{ return g(t); }); }", None),
    ("a noexcept body",
     "int shim(const T& t) noexcept { return t.width; }", None),
    ("a helper that is no shim",
     "static int help(T& t) { return t.f(); }\n"
     "int shim(const T& t) noexcept { return t.width; }", None),
    ("an unguarded body",
     "int shim(const T& t) { return t.f(); }", "neither guarded nor noexcept"),
    ("a guard named only in a comment",
     "int shim(const T& t) { /* return detail::guarded<int>( */ "
     "return t.f(); }", "neither guarded nor noexcept"),
    ("a guard named only in a string",
     'int shim(const T& t) { return t.f("return detail::guarded<int>("); }',
     "neither guarded nor noexcept"),
    ("a try block of its own",
     "int shim(const T& t) { try { return t.f(); } catch (...) { return 0; } }",
     "neither guarded nor noexcept"),
    ("work before the guard",
     "int shim(const T& t) { std::string s(t.name()); "
     'return detail::guarded<int>(t, "x", [&] { return t.f(s); }); }',
     "neither guarded nor noexcept"),
    ("work after the guard",
     'void shim(T& t) { detail::guarded<void>(t, "x", [&] { t.f(); }); '
     "t.g(); }", "code outside the guarded call"),
    ("work on the guard's result",
     'int shim(T& t) { return detail::guarded<int>(t, "x", [&] { return 1; })'
     " + t.g(); }", "code outside the guarded call"),
    ("a guard that names no type",
     'rust::Str shim(T& t) { return detail::guarded(t, "x", [&] '
     "{ return t.name(); }); }", "must name the return type, `rust::Str`"),
    ("a guard that names the type before a conversion",
     'rust::Str shim(T& t) { return detail::guarded<const char*>(t, "x", [&] '
     "{ return t.name(); }); }", "must name the return type, `rust::Str`"),
    ("a string message returned as something else",
     'std::string shim(T& t) { return detail::guarded_message("x", [&] '
     "{ return g(t); }); }", "must name the return type, `std::string`"),
    ("a return type spaced differently",
     "std::unique_ptr<T>\nshim(T& t) { return detail::guarded< "
     'std::unique_ptr< T > >(t, "x", [&] { return t.f(); }); }', None),
    ("a capture that is built first",
     'int shim(T& t) { return detail::guarded<int>(t, "x", '
     "[s = std::string(t.name())] { return f(s); }); }", "captures [&]"),
    ("a capture by value",
     'int shim(T& t) { return detail::guarded<int>(t, "x", '
     "[=] { return f(t); }); }", "captures [&]"),
    ("a body that is no lambda",
     'int shim(T& t) { return detail::guarded<int>(t, "x", body_of(t.f())); }',
     "captures [&]"),
    ("a lambda that is called",
     'int shim(T& t) { return detail::guarded<int>(t, "x", '
     "[&] { return t.f(); }()); }", "captures [&]"),
    ("a channel that is computed",
     'int shim(T& t) { return detail::guarded<int>(t.lazy(), "x", '
     "[&] { return t.f(); }); }", "the channel must be"),
    ("an operation that is computed",
     "int shim(T& t) { return detail::guarded<int>(t, t.name(), "
     "[&] { return t.f(); }); }", "the operation must be"),
    ("a fallback that is computed",
     'int shim(T& t) { return detail::guarded<int>(t, "x", '
     "std::stoi(t.name()), [&] { return t.f(); }); }", "the fallback must be"),
    ("a fallback that hides a call",
     'int shim(T& t) { return detail::guarded<int>(t, "x", '
     "(t.f(), -1), [&] { return t.f(); }); }", "the fallback must be"),
    ("a fallback from a helper that can throw",
     "static int none() { return f(); }\n"
     'int shim(T& t) { return detail::guarded<int>(t, "x", none(), '
     "[&] { return t.f(); }); }", "the fallback must be"),
    ("a fallback from a noexcept helper, for a reference",
     "static const S& none() noexcept { static const S s; return s; }\n"
     'const S& shim(const T& t) { return detail::guarded<const S&>(t, "x", '
     "none(), [&]() -> const S& { return t.s(); }); }", None),
    ("an enumerator for a fallback",
     "E shim(const T& t) { return detail::guarded<E>(detail::no_channel, "
     '"x" "y", E::None, [&] { return t.e(); }); }', None),
    ("a noexcept body that allocates",
     "int shim(const T& t) noexcept { return std::string(t.name()).size(); }",
     "yet uses"),
    ("noexcept(false)",
     "int shim(const T& t) noexcept(false) { return t.f(); }",
     "neither guarded nor noexcept"),
    ("a noexcept that depends on an expression",
     "int shim(const T& t) noexcept(noexcept(t.f())) { return t.f(); }",
     "neither guarded nor noexcept"),
    ("a shim that calls a guarded shim",
     'bool inner(T& t) { return detail::guarded<bool>(t, "x", [&] '
     "{ return t.f(); }); }\n"
     'int shim(T& t) { return detail::guarded<int>(t, "x", [&] '
     "{ return inner(t) ? 1 : 0; }); }", "calls the shim `inner`"),
    ("a helper that calls a guarded shim",
     'bool inner(T& t) { return detail::guarded<bool>(t, "x", [&] '
     "{ return t.f(); }); }\n"
     "static int help(T& t) { return oiio::inner(t); }",
     "calls the shim `inner`"),
    ("a shim that calls a noexcept shim, and members of a shim's name",
     "bool inner(T& t) noexcept { return t.width; }\n"
     'int shim(T& t) { return detail::guarded<int>(t, "x", [&] '
     "{ return inner(t) + t.shim() + u->shim() + OIIO::shim(t); }); }", None),
    ("an unguarded shim behind a region pragma and a multi-line signature",
     "#pragma region X\nstd::unique_ptr<T>\nshim(rust::Slice<const T> a,\n"
     "     int b)\n{\n    return make(a, b);\n}\n#pragma endregion",
     "neither guarded nor noexcept"),
    ("a definition that is missing", "int other() { return 0; }",
     "no definition was found"),
]


def self_test():
    failures = 0
    for title, source, wanted in SELF_TEST:
        text = "#include <x>\nnamespace oiio {\n" + source + "\n}\n"
        bridge = SELF_TEST_BRIDGE
        if " inner(" in source:
            bridge = bridge.replace("pub type T;", "pub fn inner(t: &T) -> bool;")
        if " shim(" not in source and " inner(" in source:
            text += "int shim(const T& t) noexcept { return t.width; }\n"
        _, errors = check({"x.rs": bridge}, {"x.cpp": text}, {})
        messages = [message for found in errors.values() for message in found]
        if wanted is None:
            passed = not messages
        else:
            passed = len(messages) == 1 and wanted in messages[0]
        failures += not passed
        verdict = "ok  " if passed else "FAIL"
        print(f"{verdict} {title}: {messages or 'accepted'}")
    _, errors = check(
        {"x.rs": SELF_TEST_BRIDGE},
        {"x.cpp": "int shim(const T& t) noexcept { return t.width; }"},
        {"x.h": "int shim(const T& t);"},
    )
    passed = "only one of" in "".join(errors["x.cpp"])
    failures += not passed
    print(f"{'ok  ' if passed else 'FAIL'} a header without the noexcept")
    return 1 if failures else 0


def read_all(pattern):
    return {
        path.name: path.read_text(encoding="utf-8")
        for path in sorted(SOURCES.glob(pattern))
    }


def main(arguments):
    if arguments == ["--self-test"]:
        return self_test()
    sources = read_all("*.cpp")
    shims, errors = check(read_all("*.rs"), sources, read_all("*.h"))
    if not shims:
        print("no shim found; the sources have moved or changed shape")
        return 1
    if arguments == ["--list"]:
        for file, line, name, kind in shims:
            print(f"{file}:{line}\t{kind}\t{name}")
        return 0

    named = {Path(argument).name for argument in arguments}
    unknown = (named or PENDING) - set(sources)
    if unknown:
        print(f"no such source file: {', '.join(sorted(unknown))}")
        return 1
    checked = named or set(sources) - PENDING
    messages = errors.get("bridge", [])
    messages += [m for file in sorted(checked) for m in errors[file]]
    messages += [
        f"{file}: every shim passes; remove it from PENDING"
        for file in sorted(PENDING - checked)
        if not errors[file]
    ]
    for message in messages:
        print(message)
    count = sum(file in checked for file, _, _, _ in shims)
    print(
        f"{count} of {len(shims)} shims checked, {len(messages)} problems, "
        f"{len(PENDING - checked)} files pending"
    )
    return 1 if messages else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
