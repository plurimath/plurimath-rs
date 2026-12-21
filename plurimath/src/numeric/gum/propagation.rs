use super::*;
use crate::numeric::scalar::Scalar;

const COMPONENT_FIELDS: &[&str] = &[
    "distribution",
    "half_width",
    "standard_uncertainty",
    "scale",
    "degrees_of_freedom",
    "boundary_half_width",
    "pdf_degrees_of_freedom",
    "variance_degrees_of_freedom",
];

pub(super) fn component(params: &J) -> Result<J> {
    fields(params, COMPONENT_FIELDS)?;
    let distribution = symbol_name(&params["distribution"])
        .ok_or_else(|| unsupported("unsupported component distribution"))?;
    let degrees = &params["degrees_of_freedom"];
    let pdf_degrees = &params["pdf_degrees_of_freedom"];
    let variance_degrees = params.get("variance_degrees_of_freedom");
    if distribution != "student_t" {
        if !pdf_degrees.is_null() {
            return Err(invalid("PDF degrees of freedom apply only to Student-t"));
        }
        if !degrees.is_null() && variance_degrees.is_some() {
            return Err(invalid(
                "provide only one variance degrees-of-freedom argument",
            ));
        }
    }
    let mut student_nu = None;
    let variance = match distribution {
        "rectangular" | "triangular" | "arcsine" => {
            let width = exact(&params["half_width"])?;
            if width.is_negative() {
                return Err(invalid("half-width must be nonnegative"));
            }
            let divisor = match distribution {
                "rectangular" => 3,
                "triangular" => 6,
                _ => 2,
            };
            width.pow(2) / number(divisor)
        }
        "curvilinear_trapezoid" => {
            let width = exact(&params["half_width"])?;
            let boundary = exact(&params["boundary_half_width"])?;
            if !boundary.is_positive() || width <= boundary {
                return Err(invalid(
                    "curvilinear trapezoid needs 0 < boundary half-width < nominal half-width",
                ));
            }
            width.pow(2) / number(3) + boundary.pow(2) / number(9)
        }
        "normal" => {
            let uncertainty = exact(&params["standard_uncertainty"])?;
            if uncertainty.is_negative() {
                return Err(invalid("uncertainty must be nonnegative"));
            }
            uncertainty.pow(2)
        }
        "student_t" => {
            let scale = exact(&params["scale"])?;
            if !pdf_degrees.is_null() && !degrees.is_null() {
                return Err(invalid(
                    "use variance_degrees_of_freedom separately from Student-t PDF degrees",
                ));
            }
            let nu = exact(if pdf_degrees.is_null() {
                degrees
            } else {
                pdf_degrees
            })?;
            let difference = &nu - Q::from_integer(number(2));
            if scale.is_negative() || !difference.is_positive() {
                return Err(invalid("Student-t needs nonnegative scale and nu > 2"));
            }
            let value = scale.pow(2) * &nu / difference;
            student_nu = Some(nu);
            value
        }
        _ => return Err(unsupported("unsupported component distribution")),
    };
    let mut dof = variance_degrees.unwrap_or(degrees).clone();
    if student_nu.is_some() && variance_degrees.is_none() {
        dof = symbol("unknown");
    }
    if symbol_name(&dof) == Some("unknown") {
        dof = symbol("unknown");
    } else if !dof.is_null() && !exact(&dof)?.is_positive() {
        return Err(invalid(
            "variance degrees of freedom must be positive, nil or unknown",
        ));
    }
    let mut result = json!({"variance":tagged(&variance),"distribution":symbol(distribution),"degrees_of_freedom":dof});
    if let Some(nu) = student_nu {
        result["pdf_degrees_of_freedom"] = tagged(&nu);
    }
    Ok(result)
}

fn order(params: &J) -> Result<u8> {
    match params.get("order").map_or(Some(1), J::as_u64) {
        Some(1) => Ok(1),
        Some(2) => Ok(2),
        _ => Err(invalid("order must be 1 or 2")),
    }
}

type Hessian = Vec<Vec<Q>>;
type Third = Vec<Vec<Vec<Q>>>;

fn tensors(params: &J, size: usize, incomplete: &'static str) -> Result<(Hessian, Third)> {
    if params["derivatives_complete"] != true
        || params["hessian"].is_null()
        || params["third"].is_null()
    {
        return Err(unsupported(incomplete));
    }
    let shape = || invalid("derivative tensor shape mismatch");
    fn layer(value: &J, size: usize) -> Result<&[J]> {
        value
            .as_array()
            .filter(|items| items.len() == size)
            .map(Vec::as_slice)
            .ok_or_else(|| invalid("derivative tensor shape mismatch"))
    }
    if size > 16 {
        return Err(shape());
    }
    let row = |value: &J| {
        layer(value, size)?
            .iter()
            .map(exact)
            .collect::<Result<Vec<Q>>>()
    };
    let matrix = |value: &J| {
        layer(value, size)?
            .iter()
            .map(row)
            .collect::<Result<Hessian>>()
    };
    let h = matrix(&params["hessian"])?;
    let t = layer(&params["third"], size)?
        .iter()
        .map(matrix)
        .collect::<Result<Third>>()?;
    for i in 0..size {
        for j in 0..size {
            if h[i][j] != h[j][i] {
                return Err(invalid("Hessian must be symmetric"));
            }
            for (k, t_ik) in t[i].iter().enumerate() {
                if t[i][j][k] != t[j][i][k] || t[i][j][k] != t_ik[j] {
                    return Err(invalid("third derivative tensor must be symmetric"));
                }
            }
        }
    }
    Ok((h, t))
}

fn normal_components(components: &[J]) -> bool {
    components
        .iter()
        .all(|item| symbol_name(&item["distribution"]) == Some("normal"))
}

fn components<'a>(params: &'a J, mismatch: &'static str) -> Result<(&'a [J], Vec<Q>, Vec<Q>)> {
    let components = params["components"]
        .as_array()
        .filter(|entries| {
            entries.len() <= 64 && entries.iter().all(|v| v.get("variance").is_some())
        })
        .ok_or_else(|| invalid(mismatch))?;
    let gradient = vector(&params["gradient"], mismatch)?;
    if gradient.len() != components.len() {
        return Err(invalid(mismatch));
    }
    let variances = components
        .iter()
        .map(|entry| {
            let variance = exact(&entry["variance"])?;
            if variance.is_negative() {
                return Err(invalid("negative variance"));
            }
            Ok(variance)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((components, gradient, variances))
}

pub(super) fn independent(params: &J) -> Result<J> {
    fields(
        params,
        &[
            "estimate",
            "components",
            "gradient",
            "independent",
            "guard_digits",
            "order",
            "hessian",
            "third",
            "derivatives_complete",
        ],
    )?;
    if params["independent"] != true {
        return Err(unsupported("joint dependence is unsupported"));
    }
    let order = order(params)?;
    let digits = guard(
        &params["guard_digits"],
        1000,
        "guard_digits must be positive",
    )?;
    let (components, gradient, variances) = components(params, "gradient shape mismatch")?;
    let contributions: Vec<Q> = contributions(&gradient, &variances);
    let mut variance = total(contributions.iter());
    let mut estimate = exact(&params["estimate"])?;
    if order == 2 {
        if !normal_components(components) {
            return Err(unsupported(
                "GUF2 requires normal inputs; use distribution propagation",
            ));
        }
        let n = components.len();
        let (h, t) = tensors(
            params,
            n,
            "GUF2 requires complete analytic Hessian and third derivatives",
        )?;
        (estimate, variance) = guf2_independent(estimate, variance, &gradient, &variances, &h, &t);
        if variance.is_negative() {
            return Err(unsupported("Taylor approximation gives negative variance"));
        }
        return Ok(json!({
            "estimate":tagged(&estimate),"variance":tagged(&variance),
            "standard_uncertainty":{"decimal":root_decimal(&variance,digits)?},
            "guard_digits":digits,"method":symbol("guf2"),"adequacy":symbol("not_assessed"),
            "engine":engine("independent-gum-v1"),
        }));
    }
    let unknown = components
        .iter()
        .zip(&contributions)
        .any(|(component, contribution)| {
            !contribution.is_zero()
                && symbol_name(&component["degrees_of_freedom"]) == Some("unknown")
        });
    let mut terms = Vec::new();
    if !unknown {
        for (component, contribution) in components.iter().zip(&contributions) {
            let degrees = &component["degrees_of_freedom"];
            if contribution.is_zero() || degrees.is_null() {
                continue;
            }
            let degrees = exact(degrees)?;
            if !degrees.is_positive() {
                return Err(invalid("degrees of freedom must be positive"));
            }
            terms.push((contribution, degrees));
        }
    }
    let denominator = welch_satterthwaite_denominator(terms.iter().map(|(c, nu)| (*c, nu)));
    let (effective, status) = if variance.is_zero() {
        (J::Null, "not_applicable")
    } else if unknown {
        (J::Null, "unknown")
    } else if denominator.is_zero() {
        (J::Null, "infinite")
    } else {
        (
            tagged(&effective_degrees(&variance, &denominator)),
            "finite",
        )
    };
    Ok(json!({
        "estimate":tagged(&estimate),"variance":tagged(&variance),
        "standard_uncertainty":{"decimal":root_decimal(&variance,digits)?},
        "guard_digits":digits,"method":symbol("lpu"),"adequacy":symbol("not_assessed"),
        "engine":engine("independent-gum-v1"),"effective_degrees_of_freedom":effective,
        "degrees_of_freedom_status":symbol(status),
    }))
}

/// Welch-Satterthwaite denominator `sum u_i^4 / nu_i` over the finite,
/// positive degrees of freedom `nu_i` of the nonzero contributions `u_i^2`.
fn welch_satterthwaite_denominator<'a, S: Scalar + 'a>(
    terms: impl Iterator<Item = (&'a S, &'a S)>,
) -> S {
    terms.fold(S::s_zero(), |acc, (contribution, degrees)| {
        acc.add(
            &contribution
                .mul(contribution)
                .div(degrees)
                .expect("positive degrees of freedom"),
        )
    })
}

/// `u_c^4 / denominator` for a nonzero Welch-Satterthwaite denominator.
fn effective_degrees<S: Scalar>(variance: &S, denominator: &S) -> S {
    variance
        .mul(variance)
        .div(denominator)
        .expect("nonzero denominator")
}

fn checked(value: &J) -> Result<Vec<Vec<Q>>> {
    let invalid_shape = "covariance must be a nonempty square matrix";
    let matrix = matrix(value, invalid_shape, 1)?;
    if matrix[0].len() != matrix.len() {
        return Err(invalid(invalid_shape));
    }
    check_psd(&matrix)?;
    Ok(matrix)
}

/// Symmetry and positive-semidefinite check by exact elimination.
fn check_psd<S: Scalar>(matrix: &[Vec<S>]) -> Result<()> {
    let n = matrix.len();
    for (i, row) in matrix.iter().enumerate() {
        if (0..i).any(|j| !row[j].sub(&matrix[j][i]).s_is_zero()) {
            return Err(invalid("covariance must be symmetric"));
        }
    }
    let mut remainder = matrix.to_vec();
    let not_psd = || invalid("covariance is not positive semidefinite");
    for k in 0..n {
        let pivot = remainder[k][k].clone();
        if pivot.s_is_negative() {
            return Err(not_psd());
        }
        if pivot.s_is_zero() {
            if (k + 1..n).any(|i| !remainder[i][k].s_is_zero()) {
                return Err(not_psd());
            }
            continue;
        }
        for i in k + 1..n {
            for j in i..n {
                let decrement = remainder[i][k]
                    .mul(&remainder[j][k])
                    .div(&pivot)
                    .expect("nonzero pivot");
                remainder[i][j] = remainder[i][j].sub(&decrement);
                remainder[j][i] = remainder[i][j].clone();
            }
        }
    }
    Ok(())
}

fn total<'a, S: Scalar + 'a>(items: impl Iterator<Item = &'a S>) -> S {
    items.fold(S::s_zero(), |acc, item| acc.add(item))
}

fn contributions<S: Scalar>(gradient: &[S], variances: &[S]) -> Vec<S> {
    gradient
        .iter()
        .zip(variances)
        .map(|(g, v)| g.mul(g).mul(v))
        .collect()
}

fn half<S: Scalar>(value: S) -> S {
    value.div(&S::from_i32(2)).expect("two is nonzero")
}

/// Second-order GUF2 terms for independent normal inputs.
fn guf2_independent<S: Scalar>(
    mut estimate: S,
    mut variance: S,
    gradient: &[S],
    variances: &[S],
    h: &[Vec<S>],
    t: &[Vec<Vec<S>>],
) -> (S, S) {
    for i in 0..variances.len() {
        estimate = estimate.add(&half(h[i][i].mul(&variances[i])));
        for j in 0..variances.len() {
            let term = half(h[i][j].mul(&h[i][j])).add(&gradient[i].mul(&t[i][j][j]));
            variance = variance.add(&term.mul(&variances[i]).mul(&variances[j]));
        }
    }
    (estimate, variance)
}

/// Second-order GUF2 terms for a joint multivariate normal law.
fn guf2_correlated<S: Scalar>(
    mut estimate: S,
    mut variance: S,
    projected: &[S],
    h: &[Vec<S>],
    t: &[Vec<Vec<S>>],
    covariance: &[Vec<S>],
) -> (S, S) {
    let n = covariance.len();
    let hs: Vec<_> = h.iter().map(|row| product(row, covariance)).collect();
    for i in 0..n {
        let mut contracted_third = S::s_zero();
        for j in 0..n {
            estimate = estimate.add(&half(h[i][j].mul(&covariance[i][j])));
            variance = variance.add(&half(hs[i][j].mul(&hs[j][i])));
            contracted_third = contracted_third.add(&dot(&t[i][j], &covariance[j]));
        }
        variance = variance.add(&projected[i].mul(&contracted_third));
    }
    (estimate, variance)
}

fn product<S: Scalar>(row: &[S], matrix: &[Vec<S>]) -> Vec<S> {
    (0..row.len())
        .map(|j| {
            row.iter()
                .zip(matrix)
                .fold(S::s_zero(), |acc, (a, m)| acc.add(&a.mul(&m[j])))
        })
        .collect()
}

fn dot<S: Scalar>(a: &[S], b: &[S]) -> S {
    a.iter()
        .zip(b)
        .fold(S::s_zero(), |acc, (a, b)| acc.add(&a.mul(b)))
}

/// `J C J^T` for a Jacobian and covariance.
fn propagate_matrix<S: Scalar>(jacobian: &[Vec<S>], covariance: &[Vec<S>]) -> Vec<Vec<S>> {
    jacobian
        .iter()
        .map(|row| {
            let projected = product(row, covariance);
            jacobian.iter().map(|b| dot(&projected, b)).collect()
        })
        .collect()
}

pub(super) fn correlated(params: &J) -> Result<J> {
    fields(
        params,
        &[
            "estimate",
            "components",
            "gradient",
            "covariance",
            "joint_distribution",
            "guard_digits",
            "order",
            "hessian",
            "third",
            "derivatives_complete",
        ],
    )?;
    let covariance = checked(&params["covariance"])?;
    let mismatch = "components/gradient/covariance diagonal mismatch";
    let (components, gradient, variances) = components(params, mismatch)?;
    if variances.len() != covariance.len()
        || variances
            .iter()
            .enumerate()
            .any(|(i, v)| v != &covariance[i][i])
    {
        return Err(invalid(mismatch));
    }
    let order = order(params)?;
    let digits = guard(
        &params["guard_digits"],
        1000,
        "guard_digits must be positive",
    )?;
    let mut estimate = exact(&params["estimate"])?;
    let projected = product(&gradient, &covariance);
    let mut variance = dot(&projected, &gradient);
    let law = &params["joint_distribution"];
    if order == 2 {
        if symbol_name(law) != Some("multivariate_normal") || !normal_components(components) {
            return Err(unsupported(
                "GUF2 covariance requires an explicitly joint multivariate normal law",
            ));
        }
        let (h, t) = tensors(
            params,
            covariance.len(),
            "complete analytic Hessian and third derivatives are required",
        )?;
        (estimate, variance) = guf2_correlated(estimate, variance, &projected, &h, &t, &covariance);
        if variance.is_negative() {
            return Err(unsupported(
                "Taylor covariance approximation gives negative variance",
            ));
        }
    }
    let law = if law.is_null() {
        J::Null
    } else {
        symbol(symbol_name(law).ok_or_else(|| invalid("joint_distribution must be a symbol"))?)
    };
    Ok(json!({
        "estimate":tagged(&estimate),"variance":tagged(&variance),
        "standard_uncertainty":{"decimal":root_decimal(&variance,digits)?},
        "guard_digits":digits,"method":symbol(if order == 1 {"lpu_covariance"} else {"guf2_covariance"}),"joint_distribution":law,
        "adequacy":symbol("not_assessed"),"effective_degrees_of_freedom":null,
        "degrees_of_freedom_status":symbol("not_evaluated_for_correlated_inputs"),
        "engine":engine("Gaussian-covariance-contraction-v1"),
    }))
}

pub(super) fn transform(params: &J) -> Result<J> {
    fields(
        params,
        &["estimates", "jacobian", "covariance", "guard_digits"],
    )?;
    let covariance = checked(&params["covariance"])?;
    let shape = "estimate/Jacobian shape mismatch";
    let estimates = vector(&params["estimates"], shape)?;
    let jacobian = matrix(&params["jacobian"], shape, 1)?;
    if estimates.len() != jacobian.len()
        || estimates.len() > 64
        || jacobian[0].len() != covariance.len()
    {
        return Err(invalid(shape));
    }
    let digits = guard(
        &params["guard_digits"],
        1000,
        "guard_digits must be positive",
    )?;
    let output = propagate_matrix(&jacobian, &covariance);
    let roots = output
        .iter()
        .enumerate()
        .map(|(i, row)| Ok(json!({"decimal":root_decimal(&row[i],digits)?})))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "estimates":estimates.iter().map(tagged).collect::<Vec<_>>(),
        "covariance":output.iter().map(|row| row.iter().map(tagged).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "standard_uncertainties":roots,"guard_digits":digits,"method":symbol("lpu_covariance"),
        "adequacy":symbol("not_assessed"),"effective_degrees_of_freedom":null,
        "degrees_of_freedom_status":symbol("not_evaluated_for_correlated_inputs"),
        "engine":engine("JCGM100-2008-equation13-v1"),
    }))
}

pub(super) fn correlations(params: &J) -> Result<J> {
    fields(params, &["covariance", "guard_digits"])?;
    let matrix = checked(&params["covariance"])?;
    let digits = guard(
        &params["guard_digits"],
        992,
        "guard_digits must be positive",
    )?;
    matrix
        .iter()
        .enumerate()
        .map(|(i, row)| {
            matrix
                .iter()
                .enumerate()
                .map(|(j, other)| {
                    let product = &row[i] * &other[j];
                    if product.is_zero() {
                        return Ok(J::Null);
                    }
                    let numerator = &row[j];
                    if numerator.pow(2) == product {
                        return Ok(decimal_payload(if numerator.is_negative() {
                            "-1".to_owned()
                        } else {
                            "1".to_owned()
                        }));
                    }
                    let divisor = exact_text(&root_decimal(&product, digits + 8)?)?;
                    let quotient = roundq(numerator, digits + 8)
                        .q()
                        .expect("rounded exact numerator")
                        / divisor;
                    Ok(decimal_payload(fmt_decimal(roundq(&quotient, digits))))
                })
                .collect::<Result<Vec<_>>>()
                .map(|row| json!(row))
        })
        .collect::<Result<Vec<_>>>()
        .map(|rows| json!(rows))
}
