//! The `gwt!` macro: one story, named by the clauses it is written from.
//!
//! This is the half of `pearl-gwt` that cannot be a library. A Rust test name
//! is an identifier, and only a procedural macro can turn a sentence into one.
//! Everything the generated test does at run time -- the room, the effects,
//! the audit -- lives in `pearl-gwt`, so this crate stays a parser and nothing
//! else.
//!
//! The grammar is four statements:
//!
//! ```text
//! gwt! {
//!     effects(home, env, process);   // optional, first
//!     #[tokio::test]                 // optional, attributes win
//!     async                          // optional, with an attribute
//!     given "the state"     { ... }
//!     when "the one action" { ... }
//!     then "what is seen"   { ... }
//! }
//! ```
//!
//! The test is named `given_<state>_when_<action>_then_<outcome>`, with every
//! word lowercased and every run of punctuation turned into one underscore, so
//! `given "a setting written as ␠"` becomes `given_a_setting_written_as`.
//!
//! Attributes replace the generated `#[test]`: that is how an asynchronous
//! story names its runtime, and how `#[cfg(unix)]` keeps a story off a platform
//! it cannot run on.

use proc_macro2::{
    Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree,
};
use quote::{quote, quote_spanned};

/// `gwt!` expands to one test whose name is read from its clauses.
#[proc_macro]
pub fn gwt(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    match parse(input.into()) {
        Ok(story) => story.emit().into(),
        Err(fail) => fail.emit().into(),
    }
}

/// A grammar mistake, reported at the token that caused it.
struct Fail {
    span: Span,
    said: String,
}

impl Fail {
    fn new(span: Span, said: impl Into<String>) -> Fail {
        Fail {
            span,
            said: said.into(),
        }
    }

    fn emit(self) -> TokenStream {
        let said = Literal::string(&self.said);
        quote_spanned! { self.span => compile_error!(#said); }
    }
}

/// One story, still in the shape it was written in.
struct Story {
    docs: Vec<TokenStream>,
    attrs: Vec<TokenStream>,
    tickets: Vec<Ident>,
    is_async: bool,
    given: Vec<(String, TokenStream)>,
    when: Option<(String, TokenStream)>,
    then: Option<(String, TokenStream)>,
}

fn parse(input: TokenStream) -> Result<Story, Fail> {
    let mut reader = Reader::new(input);
    let mut story = Story {
        docs: Vec::new(),
        attrs: Vec::new(),
        tickets: Vec::new(),
        is_async: false,
        given: Vec::new(),
        when: None,
        then: None,
    };
    while reader.eat_punct('#') {
        let attr = reader.group(Delimiter::Bracket, "an attribute after `#`")?;
        // A `///` line arrives as `#[doc = "..."]`; it says why the story is
        // shaped this way, so it stays on the story rather than counting as
        // the attribute that replaces the harness's own `#[test]`.
        let doc = matches!(attr.clone().into_iter().next(), Some(TokenTree::Ident(ref id)) if id == "doc");
        let attr = attribute(attr);
        if doc {
            story.docs.push(attr);
        } else {
            story.attrs.push(attr);
        }
    }
    if reader.eat_word("effects") {
        let listed = reader.group(Delimiter::Parenthesis, "the effects in `( ... )`")?;
        let mut inner = Reader::new(listed);
        while !inner.done() {
            let ticket = inner.ident("a ticket such as `home`")?;
            let named = ticket.to_string();
            if !matches!(named.as_str(), "home" | "env" | "process") {
                return Err(Fail::new(
                    ticket.span(),
                    format!(
                        "`{named}` is not an effect: the tickets are `home`, `env` and `process`"
                    ),
                ));
            }
            story.tickets.push(ticket);
            if !inner.eat_punct(',') {
                break;
            }
        }
        if !inner.done() {
            return Err(Fail::new(
                inner.here(),
                "the effect list is `(home, env, process)`",
            ));
        }
        if !reader.eat_punct(';') {
            return Err(Fail::new(reader.here(), "`effects(...)` ends with `;`"));
        }
    }
    if reader.eat_word("async") {
        story.is_async = true;
        if story.attrs.is_empty() {
            return Err(Fail::new(
                reader.here(),
                "an async story names its runtime: `#[tokio::test]` or the like, \
                 because an attribute replaces the generated `#[test]`",
            ));
        }
    }
    while !reader.done() {
        if story.then.is_some() {
            return Err(Fail::new(reader.here(), "`then` ends the story"));
        }
        let (word, span) = reader.word("`given`, `when` or `then`")?;
        match word.as_str() {
            "given" => {
                if story.when.is_some() {
                    return Err(Fail::new(
                        span,
                        "`given` comes before `when`: the state, then the action",
                    ));
                }
                let (text, body) = clause(&mut reader)?;
                story.given.push((text, body));
            }
            "when" => {
                if story.when.is_some() {
                    return Err(Fail::new(span, "a story has one `when`"));
                }
                if story.given.is_empty() {
                    return Err(Fail::new(
                        span,
                        "a story opens with `given`: say the state before the action",
                    ));
                }
                let (text, body) = clause(&mut reader)?;
                story.when = Some((text, body));
            }
            "then" => {
                if story.when.is_none() {
                    return Err(Fail::new(span, "`then` needs a `when` before it"));
                }
                let (text, body) = clause(&mut reader)?;
                story.then = Some((text, body));
            }
            other => {
                return Err(Fail::new(
                    span,
                    format!("expected `given`, `when` or `then`, found `{other}`"),
                ));
            }
        }
    }
    if story.given.is_empty() {
        return Err(Fail::new(
            Span::call_site(),
            "a story opens with `given`: say the state before the action",
        ));
    }
    if story.when.is_none() {
        return Err(Fail::new(
            Span::call_site(),
            "a story needs one `when`: the action, and only one",
        ));
    }
    if story.then.is_none() {
        return Err(Fail::new(
            Span::call_site(),
            "a story needs a `then`: what the person sees afterwards",
        ));
    }
    Ok(story)
}

/// `given "the words" { the body }`
fn clause(reader: &mut Reader) -> Result<(String, TokenStream), Fail> {
    let (text, span) = reader.text("the words of the clause, in `\"...\"`")?;
    if slug(&text).is_empty() {
        return Err(Fail::new(
            span,
            "a clause needs words: the name is read from them",
        ));
    }
    let body = reader.body();
    Ok((text, body))
}

impl Story {
    /// The name the story is filed under, built from its clauses.
    fn name(&self) -> String {
        let mut name = String::from("given");
        for (at, (text, _)) in self.given.iter().enumerate() {
            if at > 0 {
                name.push_str("_and");
            }
            name.push('_');
            name.push_str(&slug(text));
        }
        name.push_str("_when_");
        if let Some((text, _)) = &self.when {
            name.push_str(&slug(text));
        }
        name.push_str("_then_");
        if let Some((text, _)) = &self.then {
            name.push_str(&slug(text));
        }
        name
    }

    fn emit(&self) -> TokenStream {
        let name = self.name();
        let ident = Ident::new(&name, Span::call_site());
        let filed = Literal::string(&name);
        let tickets = self.tickets.iter().map(ToString::to_string);
        let tickets = tickets.map(|ticket| Literal::string(&ticket));
        let docs = &self.docs;
        let attrs = &self.attrs;
        // An attribute replaces the generated `#[test]`, so a story that names
        // a runtime or a platform keeps the only attribute the harness reads.
        let default = if attrs.is_empty() {
            quote!(#[test])
        } else {
            quote!()
        };
        // Each clause is a block of its own, so a body's bindings stay in it
        // and a body that ends in an expression still reads as a statement.
        let given: Vec<TokenStream> = self
            .given
            .iter()
            .map(|(_, body)| quote! { { #body }; })
            .collect();
        let when = self.when.as_ref().map(|(_, body)| quote! { { #body }; });
        let then = self.then.as_ref().map(|(_, body)| quote! { { #body }; });
        let when = when.as_ref().unwrap();
        let then = then.as_ref().unwrap();
        let open = quote! {
            let mut __story = ::pearl_gwt::Story::begin(
                ::std::concat!(::std::env!("CARGO_CRATE_NAME"), "/", #filed),
                &[#(#tickets),*],
                ::std::option_env!("CARGO_TARGET_TMPDIR"),
            );
        };
        // The bindings are the clause blocks' only door to the story, and a
        // story may read none of them, so the borrow is spent deliberately.
        let clauses = quote! {
            let story = &mut __story;
            let _ = &mut *story;
            #(#given)*
            #when
            #then
        };
        if self.is_async {
            return quote! {
                #(#docs)*
                #(#attrs)*
                async fn #ident() {
                    #open
                    {
                        #clauses
                    }
                    ::pearl_gwt::Story::finish(__story, ::std::result::Result::Ok(()));
                }
            };
        }
        quote! {
            #(#docs)*
            #(#attrs)*
            #default
            fn #ident() {
                #open
                let __body = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {
                    #clauses
                }));
                ::pearl_gwt::Story::finish(__story, __body);
            }
        }
    }
}

/// A name for a test: lowercase words, one underscore between them.
fn slug(text: &str) -> String {
    let mut name = String::new();
    let mut gap = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if gap && !name.is_empty() {
                name.push('_');
            }
            gap = false;
            name.extend(ch.to_lowercase());
        } else {
            gap = true;
        }
    }
    name
}

/// The token stream being read, one token at a time.
struct Reader {
    tokens: Vec<TokenTree>,
    at: usize,
}

impl Reader {
    fn new(tokens: TokenStream) -> Reader {
        Reader {
            tokens: tokens.into_iter().collect(),
            at: 0,
        }
    }

    fn done(&self) -> bool {
        self.at >= self.tokens.len()
    }

    fn here(&self) -> Span {
        self.tokens
            .get(self.at)
            .map_or_else(Span::call_site, TokenTree::span)
    }

    fn peek(&self) -> Option<&TokenTree> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Option<TokenTree> {
        let token = self.peek().cloned();
        if token.is_some() {
            self.at += 1;
        }
        token
    }

    fn eat_punct(&mut self, want: char) -> bool {
        match self.peek() {
            Some(TokenTree::Punct(punct)) if punct.as_char() == want => {
                self.at += 1;
                true
            }
            _ => false,
        }
    }

    fn eat_word(&mut self, want: &str) -> bool {
        match self.peek() {
            Some(TokenTree::Ident(ident)) if ident.to_string() == want => {
                self.at += 1;
                true
            }
            _ => false,
        }
    }

    fn word(&mut self, want: &str) -> Result<(String, Span), Fail> {
        match self.next() {
            Some(TokenTree::Ident(ident)) => Ok((ident.to_string(), ident.span())),
            Some(token) => Err(Fail::new(token.span(), format!("expected {want}"))),
            None => Err(Fail::new(
                Span::call_site(),
                format!("expected {want}, found the end"),
            )),
        }
    }

    fn ident(&mut self, want: &str) -> Result<Ident, Fail> {
        match self.next() {
            Some(TokenTree::Ident(ident)) => Ok(ident),
            Some(token) => Err(Fail::new(token.span(), format!("expected {want}"))),
            None => Err(Fail::new(
                Span::call_site(),
                format!("expected {want}, found the end"),
            )),
        }
    }

    fn group(&mut self, delimiter: Delimiter, want: &str) -> Result<TokenStream, Fail> {
        match self.next() {
            Some(TokenTree::Group(group)) if group.delimiter() == delimiter => Ok(group.stream()),
            Some(token) => Err(Fail::new(token.span(), format!("expected {want}"))),
            None => Err(Fail::new(
                Span::call_site(),
                format!("expected {want}, found the end"),
            )),
        }
    }

    /// A clause body is optional: a sentence that needs no statements ends at
    /// its own words, and the framework still names the story by it.
    fn body(&mut self) -> TokenStream {
        match self.peek() {
            Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace => {
                let body = group.stream();
                self.at += 1;
                body
            }
            _ => TokenStream::new(),
        }
    }

    fn text(&mut self, want: &str) -> Result<(String, Span), Fail> {
        match self.next() {
            Some(TokenTree::Literal(literal)) => {
                let span = literal.span();
                let written = literal.to_string();
                let inner = written
                    .strip_prefix('"')
                    .and_then(|rest| rest.strip_suffix('"'))
                    .ok_or_else(|| Fail::new(span, format!("expected {want}")))?;
                if inner.contains('\\') {
                    return Err(Fail::new(
                        span,
                        "a clause names its words, so it needs no escape sequence",
                    ));
                }
                Ok((inner.to_string(), span))
            }
            Some(token) => Err(Fail::new(token.span(), format!("expected {want}"))),
            None => Err(Fail::new(
                Span::call_site(),
                format!("expected {want}, found the end"),
            )),
        }
    }
}

/// `#[ ... ]`, the one token pair a body may put before its first clause.
fn attribute(inner: TokenStream) -> TokenStream {
    let mut tokens = TokenStream::new();
    tokens.extend([
        TokenTree::Punct(Punct::new('#', Spacing::Alone)),
        TokenTree::Group(Group::new(Delimiter::Bracket, inner)),
    ]);
    tokens
}
