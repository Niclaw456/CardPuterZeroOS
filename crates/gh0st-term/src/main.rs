use gh0st_term::app::{Options, Term};

fn main() {
    // The phone page's server, run by gh0st-term-web.service.
    if std::env::args().nth(1).as_deref() == Some("--web") {
        std::process::exit(gh0st_term::web::main());
    }
    gh0st_app::run(Term::new(Options::from_args(std::env::args().skip(1))));
}
