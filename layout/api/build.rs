//! Select what a product's own plan needs of the solvers.
#[path = "../../plan/build/product.rs"]
#[allow(dead_code)]
mod product;

fn main() {
    product::marked("exact_safe_alignment", product::code_links::SAFE_ALIGNMENT);
}
