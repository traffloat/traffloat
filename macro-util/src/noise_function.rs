use std::ops::BitOrAssign;

use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote, quote_spanned};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;

pub fn pm2(input: TokenStream) -> syn::Result<TokenStream> {
    let syn::DeriveInput { data, generics, ident, .. } = syn::parse2(input)?;
    let syn::Data::Struct(data) = data else {
        return Err(syn::Error::new_spanned(ident, "NoiseFunction can only be derived on structs"));
    };

    let mut input_fields = Vec::new();
    let mut output_fields = Vec::new();
    let mut refmut_fields = Vec::new();

    let mut param_infos = Vec::new();
    let mut output_infos = Vec::new();
    let mut option_infos = Vec::new();

    let mut next_pos_opt = Some(0);
    let mut output_reg_count = 0usize;
    let mut construct_fields = Vec::with_capacity(data.fields.len());

    fn next_pos_arg(
        span: Span,
        field_ty: &syn::Type,
        next_pos_opt: &mut Option<usize>,
        variadic: bool,
    ) -> syn::Result<TokenStream> {
        let Some(next_pos) = next_pos_opt else {
            return Err(syn::Error::new(
                span,
                "variadic fields must be the last input/refmut field",
            ));
        };
        Ok(if variadic {
            let pos = *next_pos;
            *next_pos_opt = None;
            quote_spanned! { span =>
                <#field_ty>::try_from(pos_args.get(#pos..).expect("previous pos-1 get did not fail"))
                    .map_err(|err| err.to_string())?
            }
        } else {
            let pos = *next_pos;
            *next_pos += 1;
            quote_spanned! { span =>
                *pos_args.get(#pos).ok_or_else(|| format!("Not enough parameters passed to function ({})", #pos))?
            }
        })
    }

    for (field_index, field) in data.fields.iter().enumerate() {
        let field_ident = field.ident.as_ref().ok_or_else(|| {
            syn::Error::new(Span::call_site(), "NoiseFunction can only be derived on named structs")
        })?;
        let field_ty = &field.ty;

        let attr_option = test_attr::<OptionAttr>(&field.attrs, "option")?;
        let attr_input = test_attr::<InOutAttr>(&field.attrs, "input")?;
        let attr_output = test_attr::<InOutAttr>(&field.attrs, "output")?;
        let attr_refmut = test_attr::<InOutAttr>(&field.attrs, "refmut")?;

        let construct = match (attr_option, attr_input, attr_output, attr_refmut) {
            (Some(attr), None, None, None) => {
                let Some(type_) = attr.type_ else {
                    return Err(syn::Error::new_spanned(
                        field_ident,
                        "option fields must mark the OptionType",
                    ));
                };
                option_infos.push(quote! {
                    OptionInfo {
                        name: stringify!(#field_ident),
                        ty: OptionType::#type_,
                    }
                });
                if type_ == "Register" {
                    quote_spanned! { field.span() =>
                        reg_options.iter().find(|&&(k, _)| k == stringify!(#field_ident))
                            .map(|&(_, v)| v)
                            .ok_or_else(|| {
                                format!("Missing required option `{}`", stringify!(#field_ident))
                            })?
                    }
                } else if type_ == "FromStr" {
                    quote_spanned! { field.span() =>
                        str_options.iter().find(|&&(k, _)| k == stringify!(#field_ident))
                            .map(|&(_, v)| v)
                            .ok_or_else(|| {
                                format!("Missing required option `{}`", stringify!(#field_ident))
                            })?
                            .parse::<#field_ty>()
                            .map_err(|err| err.to_string())?
                    }
                } else {
                    return Err(syn::Error::new_spanned(type_, "unknown option type"));
                }
            }
            (None, Some(attr), None, None) => {
                let variadic = attr.variadic;
                input_fields.push(attr.push_register_ts(field_ident));
                param_infos.push(quote_spanned! { field.span() =>
                    ParamInfo {
                        name: stringify!(#field_ident),
                        variadic: #variadic,
                        refmut: false,
                    }
                });

                next_pos_arg(field.span(), field_ty, &mut next_pos_opt, variadic)?
            }
            (None, None, Some(attr), None) => {
                output_fields.push(attr.push_register_ts(field_ident));
                output_infos.push(quote_spanned! { field.span() =>
                    OutputInfo {
                        name: stringify!(#field_ident),
                    }
                });

                let pos = output_reg_count;
                output_reg_count += 1;
                quote_spanned! { field.span() =>
                    *output_regs.get(#pos).ok_or_else(|| format!("Not enough outputs provided for function ({})", #pos))?
                }
            }
            (None, None, None, Some(attr)) => {
                refmut_fields.push(attr.push_register_ts(field_ident));
                let variadic = attr.variadic;
                param_infos.push(quote_spanned! { field.span() =>
                    ParamInfo {
                        name: stringify!(#field_ident),
                        variadic: #variadic,
                        refmut: true,
                    }
                });

                next_pos_arg(field.span(), field_ty, &mut next_pos_opt, variadic)?
            }
            (None, None, None, None) => {
                quote_spanned! { field.span() => Default::default() }
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    field,
                    "a field must be at most one of #[option] #[input], #[output] or #[refmut]",
                ));
            }
        };
        construct_fields.push(quote!(#field_ident: (#construct)));
    }

    let (impl_generics, type_generics, where_generics) = generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics FunctionTrait for #ident #type_generics #where_generics {
            fn collect_inputs(&self, registers: &mut Vec<Register>) {
                #(#input_fields)*
            }

            fn collect_outputs(&self, registers: &mut Vec<Register>) {
                #(#output_fields)*
            }

            fn collect_refmuts(&self, registers: &mut Vec<Register>) {
                #(#refmut_fields)*
            }
        }

        impl #impl_generics GetInfo for #ident #type_generics #where_generics {
            fn info() -> FunctionInfo {
                FunctionInfo {
                    params: &[#(#param_infos,)*],
                    outputs: &[#(#output_infos,)*],
                    options: &[#(#option_infos,)*],
                    construct: Box::new(|
                        pos_args: &[Register],
                        output_regs: &[Register],
                        reg_options: &[(&str, Register)],
                        str_options: &[(&str, &str)],
                    | {
                        Ok(Function::from(Self {
                            #(#construct_fields),*
                        }))
                    }),
                }
            }
        }
    })
}

fn test_attr<A: Parse + BitOrAssign + Default>(
    attrs: &[syn::Attribute],
    name: &str,
) -> syn::Result<Option<A>> {
    for attr in attrs {
        if attr.path().is_ident(name) {
            let mut args = A::default();
            if let syn::Meta::List(list) = &attr.meta {
                for arg in
                    list.parse_args_with(Punctuated::<A, syn::Token![,]>::parse_terminated)?
                {
                    args |= arg;
                }
            }
            return Ok(Some(args));
        }
    }
    Ok(None)
}

#[derive(Default)]
struct InOutAttr {
    variadic: bool,
}

impl Parse for InOutAttr {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let lh = input.lookahead1();
        if lh.peek(kw::var) {
            input.parse::<kw::var>()?;
            Ok(Self { variadic: true })
        } else {
            Err(lh.error())
        }
    }
}

impl BitOrAssign for InOutAttr {
    fn bitor_assign(&mut self, other: Self) { self.variadic |= other.variadic; }
}

impl InOutAttr {
    fn push_register_ts(&self, field_ident: &syn::Ident) -> TokenStream {
        if self.variadic {
            quote! {
                registers.extend(self.#field_ident.iter().copied());
            }
        } else {
            quote! {
                registers.push(self.#field_ident);
            }
        }
    }
}

#[derive(Default)]
struct OptionAttr {
    type_: Option<syn::Ident>,
}

impl Parse for OptionAttr {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let lh = input.lookahead1();
        if lh.peek(syn::Token![type]) {
            input.parse::<syn::Token![type]>()?;
            input.parse::<syn::Token![=]>()?;
            Ok(Self { type_: Some(input.parse()?) })
        } else {
            Err(lh.error())
        }
    }
}

impl BitOrAssign for OptionAttr {
    fn bitor_assign(&mut self, other: Self) { self.type_ = self.type_.take().or(other.type_); }
}

mod kw {
    syn::custom_keyword!(var);
}
